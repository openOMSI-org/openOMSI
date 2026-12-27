use std::sync::atomic::{AtomicBool, Ordering};

// (alone in its program: it drops the listings all the time, and other tests rely on theirs)
#[test]
fn a_new_file_is_found_while_other_threads_list_its_folder() {
    let dir = std::env::temp_dir().join(format!("omsi-cfg-new-files-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for i in 0..300 {
        std::fs::write(dir.join(format!("old{i}.owt")), "").unwrap();
    }
    omsi_cfg::add_content_root(dir.clone());
    let done = AtomicBool::new(false);
    let missed = std::thread::scope(|s| {
        for _ in 0..3 {
            s.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    omsi_cfg::find_in_roots("none.owt");
                }
            });
        }
        let missed = (0..500)
            .filter(|i| {
                let name = format!("new{i}.owt");
                std::fs::write(dir.join(&name), "").unwrap();
                omsi_cfg::content_changed();
                std::thread::yield_now();
                let found = omsi_cfg::find_in_roots(&name).is_some();
                std::fs::remove_file(dir.join(&name)).unwrap();
                !found
            })
            .count();
        done.store(true, Ordering::Relaxed);
        missed
    });
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(missed, 0);
}
