use super::*;

#[test]
fn seven_zip_skips_refused_names_and_ignores_stored_file_modes() {
    let dir = tmp("7zodd");
    let src = dir.join("pack.7z");
    let mut writer = sevenz_rust2::ArchiveWriter::create(&src).unwrap();
    let mut unreadable = sevenz_rust2::ArchiveEntry::new_file("Vehicles/Foo/foo.bus");
    unreadable.has_windows_attributes = true;
    unreadable.windows_attributes = 0x8000 | (0o100000 << 16);
    writer
        .push_archive_entry(unreadable, Some(&b"[friendlyname]"[..]))
        .unwrap();
    writer
        .push_archive_entry(
            sevenz_rust2::ArchiveEntry::new_file("Vehicles/Foo/notes."),
            Some(&b"x"[..]),
        )
        .unwrap();
    writer
        .push_archive_entry(
            sevenz_rust2::ArchiveEntry::new_file("../outside.txt"),
            Some(&b"x"[..]),
        )
        .unwrap();
    writer.finish().unwrap();
    let job = Job {
        id: 0,
        source: src.clone(),
        mode: InstallMode::Auto,
        from_inbox: false,
        cancel: AtomicBool::new(false),
        progress: Mutex::new(Progress::default()),
        bytes_done: AtomicU64::new(0),
        files_done: AtomicU64::new(0),
        linked: Mutex::new(Vec::new()),
        stall_at: u64::MAX,
    };
    let dest = dir.join("staging");
    unpack_archive(&job, &dir, &src, &dest, ArchiveKind::SevenZip).unwrap();
    let staged = dest.join("Vehicles/Foo/foo.bus");
    assert_eq!(std::fs::read(&staged).unwrap(), b"[friendlyname]");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&staged).unwrap().permissions().mode();
        assert_eq!(mode & 0o600, 0o600, "{mode:o}");
    }
    assert_eq!(
        std::fs::read_dir(dest.join("Vehicles/Foo"))
            .unwrap()
            .count(),
        1
    );
    assert!(!dir.join("outside.txt").exists());
    assert_eq!(job.snapshot().warnings.len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}
