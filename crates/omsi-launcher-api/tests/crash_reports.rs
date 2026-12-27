//! The player's answer about crash reports, changed as the launcher changes it.

use serde_json::{Value, json};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct Launcher;

impl omsi_launcher_api::Platform for Launcher {
    fn renderer(&self, _: Value, _: Duration) -> Result<(Value, Vec<u8>), String> {
        Err("no renderer".into())
    }
}

fn answer(value: &str) {
    let patch = json!({ "patch": { "crash_reports": value } });
    omsi_launcher_api::call("settings_patch", &patch, &Launcher).unwrap();
}

fn crash(dir: &Path, started: u64) {
    let record = json!({
        "version": "0.3.67", "build": "abc1234", "os": "linux", "architecture": "x86_64", "end": "open",
        "error": {"message": "attempt to divide by zero", "file": "crates/omsi-sim/src/bus.rs", "line": 12, "stack": []},
    });
    // (no system gives out this process id)
    let name = format!("{started}-4000000000-0.json");
    std::fs::write(dir.join(name), record.to_string()).unwrap();
}

#[test]
fn a_no_also_holds_for_the_crashes_of_its_time() {
    static CAME: AtomicUsize = AtomicUsize::new(0);
    let service = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", service.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in service.incoming().flatten() {
            CAME.fetch_add(1, Ordering::SeqCst);
            let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
            while stream.read(&mut [0; 4096]).is_ok_and(|n| n > 0) {}
            let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
        }
    });
    let home = std::env::temp_dir().join(format!("omsi-crash-answer-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let dir = home.join("diagnostics");
    std::fs::create_dir_all(&dir).unwrap();
    // SAFETY: the only test of this program, before it reads the environment.
    unsafe {
        std::env::set_var("OMSI_USER_DIR", &home);
        std::env::set_var("OMSI_CRASH_REPORTS_URL", url);
    }
    let is = |started: u64, state: &str| {
        dir.join(format!("{started}-4000000000-0.{state}.json"))
            .exists()
    };
    // (again and again: one round of sending may still be ending)
    let yes_sends = |started: u64| {
        let until = Instant::now() + Duration::from_secs(20);
        while !is(started, "sent") && Instant::now() < until {
            answer("on");
            std::thread::sleep(Duration::from_millis(50));
        }
        is(started, "sent")
    };

    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let ago = |seconds: u64| now.as_secs() - seconds;

    // never answered, then yes: the question says that the last 30 days are included
    crash(&dir, ago(90));
    assert!(yes_sends(ago(90)));

    // no, a crash, then yes at once: nothing ran between them to set the crash aside
    answer("off");
    crash(&dir, ago(60));
    answer("on");

    // no, and the crash cannot be set aside: a folder has the name it would get
    answer("off");
    assert!(is(ago(60), "kept"));
    crash(&dir, ago(30));
    let wall = dir.join(format!("{}-4000000000-0.kept.json", ago(30)));
    std::fs::create_dir_all(wall.join("full")).unwrap();
    answer("off");
    let stuck = dir.join(format!("{}-4000000000-0.json", ago(30)));
    assert!(stuck.exists());

    // yes: only a game started after it goes
    let later = now.as_secs() + 3600;
    crash(&dir, later);
    assert!(yes_sends(later));
    assert!(stuck.exists() && !is(ago(60), "sent") && !is(ago(30), "sent"));
    assert_eq!(CAME.load(Ordering::SeqCst), 2);
    let _ = std::fs::remove_dir_all(&home);
}
