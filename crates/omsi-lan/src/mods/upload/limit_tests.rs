//! What one request may hold, and what is read before it may go.

use super::kept_back_tests::{manifest_of, temp, write};
use super::*;
use crate::mods::budget::Budget;
use crate::mods::failure::says;
use crate::mods::vehicles;

fn said(ask: impl FnOnce(&mut Vec<u8>) -> std::io::Result<()>) -> String {
    let mut out = Vec::new();
    ask(&mut out).unwrap();
    let line = out.split(|b| *b == b'\n').next().unwrap();
    String::from_utf8_lossy(line).to_string()
}

/// Gives `data` a part at a time and notes what `budget` holds before each.
struct Slow<'a> {
    data: &'a [u8],
    budget: &'a Budget,
    held: Vec<u64>,
}

impl Read for Slow<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.held.push(self.budget.held());
        let n = buf.len().min(300 << 10);
        self.data.read(&mut buf[..n])
    }
}

#[test]
fn a_body_is_held_as_far_as_it_has_come() {
    let data = vec![7u8; 5 << 20];
    let budget = Budget::new(8 << 20);
    let mut input = Slow {
        data: &data,
        budget: &budget,
        held: Vec::new(),
    };
    let (body, held) = read_body(&mut input, data.len() as u64, &budget)
        .unwrap()
        .unwrap();
    assert_eq!(body, data);
    assert_eq!(budget.held(), data.len() as u64);
    assert_eq!(input.held[0], 1 << 20, "the first part only");
    drop(held);
    // no room for the rest: it is read past and nothing stays held
    let other = budget.hold(1 << 20).unwrap();
    let big = vec![1u8; 9 << 20];
    let mut input = &big[..];
    assert!(
        read_body(&mut input, big.len() as u64, &budget)
            .unwrap()
            .is_none()
    );
    assert!(input.is_empty());
    assert_eq!(budget.held(), 1 << 20);
    drop(other);
    // alone, a body larger than the budget comes
    assert!(
        read_body(&mut &big[..], big.len() as u64, &budget)
            .unwrap()
            .is_some()
    );
}

#[test]
fn a_bus_of_more_than_the_most_is_not_taken() {
    let _turn = vehicles::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _travel = let_buses_travel();
    let store_dir = temp("large-store");
    vehicles::open_for_test(&store_dir);
    accept(true);
    let files = MAX_BUS / crate::mods::MAX_FILE;
    let offer = |files: u64| {
        let dir = temp("large-files");
        let mut m = manifest_of(
            "Vehicles/Large/b.bus",
            &write(&dir, &[("Vehicles/Large/b.bus", b"[model]\n")]),
        );
        m.entries.extend((0..files).map(|k| Entry {
            path: format!("Vehicles/Large/t{k}.dat"),
            size: crate::mods::MAX_FILE,
            sha256: format!("{:064x}", k + 1),
        }));
        let body = serde_json::to_vec(&m).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        said(|o| Incoming::default().offer_pieces(&mut &body[..], o, body.len() as u64))
    };
    assert!(offer(files - 1).starts_with("OK "));
    assert_eq!(offer(files), "ERR Vehicles/Large/b.bus: too large");
    accept(false);
    let _ = std::fs::remove_dir_all(&store_dir);
}

#[test]
fn a_file_asked_for_whole_is_read_once_and_only_when_it_may_go() {
    let _turn = vehicles::TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _asks = vehicles::ask_for_test();
    let store_dir = temp("whole-store");
    vehicles::open_for_test(&store_dir);
    let dir = temp("whole-files");
    let files = write(
        &dir,
        &[
            ("Vehicles/Whole/b.bus", b"[model]\nwhole.cfg\n"),
            ("Vehicles/Whole/t.dat", b"a file of the bus asked for whole"),
        ],
    );
    let fp = keep_files("Vehicles/Whole/b.bus", files.clone()).unwrap();
    let m = manifest_of("Vehicles/Whole/b.bus", &files);
    let sha = Sha256::parse(&m.entries[1].sha256).unwrap();
    let read = || vehicles::served_files_held().0;
    let before = read();
    assert_eq!(
        said(|o| send_blob(o, &sha)),
        format!("ERR {}", says::NO_SUCH_FILE)
    );
    assert_eq!(read(), before, "not read for who may not have it");
    vehicles::decide(&fp, true, "an admin").unwrap();
    for _ in 0..2 {
        let size = m.entries[1].size;
        assert_eq!(said(|o| send_blob(o, &sha)), format!("OK {size}"));
        assert_eq!(read(), before + 1, "one copy for all who ask");
    }
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&store_dir);
}
