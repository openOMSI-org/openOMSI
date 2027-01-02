//! What players sent stays within bounds, and what is kept or under way is left alone.

use super::*;
use std::time::{Duration, SystemTime};

const HOUR: u64 = 3600;

fn unused_since(path: &Path, hours: u64) {
    let f = std::fs::File::options().write(true).open(path).unwrap();
    f.set_modified(SystemTime::now() - Duration::from_secs(hours * HOUR))
        .unwrap();
}

fn blob_of(kept: &Buses, e: &Entry) -> PathBuf {
    let g = kept.lock();
    g.as_ref().unwrap().store.unused_for(e).unwrap().0
}

fn bus(name: &str) -> (VehicleManifest, Vec<u8>) {
    let data = format!("[model]\n{name}.cfg\n").into_bytes();
    let e = entry(&format!("Vehicles/{name}/{name}.bus"), &data);
    let m = VehicleManifest {
        bus: e.path.clone(),
        entries: vec![e],
    };
    (m.validated().unwrap(), data)
}

#[test]
fn files_of_a_bus_never_finished_go_after_a_while() {
    let store = temp("unfinished");
    let kept = Buses::default();
    kept.open_in(&store).unwrap();
    let (whole, data) = bus("Whole");
    kept.put_sent(&whole.entries[0], &data).unwrap();
    kept.commit(whole.clone()).unwrap();
    let (left, left_data) = bus("Left");
    let (coming, coming_data) = bus("Coming");
    let (recent, recent_data) = bus("Recent");
    let (own, own_data) = bus("Own");
    kept.put_sent(&left.entries[0], &left_data).unwrap();
    kept.put_sent(&coming.entries[0], &coming_data).unwrap();
    kept.put_sent(&recent.entries[0], &recent_data).unwrap();
    // (a file this game fetched for itself is none of them)
    kept.put(&own.entries[0], &own_data).unwrap();
    let blobs: Vec<PathBuf> = [&whole, &left, &coming, &own, &recent]
        .iter()
        .map(|m| blob_of(&kept, &m.entries[0]))
        .collect();
    for b in &blobs[..4] {
        unused_since(b, 7);
    }
    // known after a restart too
    drop(kept);
    let kept = Buses::default();
    kept.open_in(&store).unwrap();
    for b in &blobs[..4] {
        unused_since(b, 7);
    }
    let lease = kept.lease(&coming);
    kept.tidy_unused();
    let there: Vec<bool> = blobs.iter().map(|b| b.exists()).collect();
    assert_eq!(there, [true, false, true, true, true]);
    drop(lease);
    // the disk short: no more than is needed
    unused_since(&blobs[4], 2);
    assert_eq!(
        kept.drop_loose(1, waiting::LOOSE_GRACE),
        coming.entries[0].size
    );
    assert!(!blobs[2].exists() && blobs[4].exists());
    let _ = std::fs::remove_dir_all(&store);
}

#[test]
fn the_buses_that_wait_take_each_others_place_and_never_an_approved_ones() {
    let store = temp("most-waiting");
    let kept = Buses::default();
    kept.open_in(&store).unwrap();
    let keep = |name: &str, hours: u64| {
        let (m, data) = bus(name);
        kept.put_sent(&m.entries[0], &data).unwrap();
        let (fp, _) = kept.commit(m).unwrap();
        unused_since(&store.join(format!("vehicles/{fp}.json")), hours);
        fp
    };
    let approved = keep("Approved", 90);
    kept.decide(&approved, true, "an admin").unwrap();
    let (oldest, older, driven) = (keep("Oldest", 50), keep("Older", 40), keep("Driven", 0));
    let here = |fp: &str| kept.manifest(fp).is_some();
    let (next, _) = bus("Next");
    kept.place_for(&next, 4, u64::MAX).unwrap();
    assert!(here(&oldest), "a place is free");
    kept.place_for(&next, 3, u64::MAX).unwrap();
    assert!(!here(&oldest) && here(&older) && here(&driven) && here(&approved));
    // the lists' memory, too
    kept.place_for(&next, 9, next.memory()).unwrap();
    assert!(!here(&older) && here(&driven) && here(&approved));
    // only one that is driven now is left to go: the new one is told to come back
    assert!(kept.place_for(&next, 1, u64::MAX).is_err());
    assert!(here(&driven) && here(&approved));
    // a bus kept already needs no place
    assert!(kept.place_for(&bus("Driven").0, 1, 1).is_ok());
    let _ = std::fs::remove_dir_all(&store);
}

#[test]
fn refused_files_are_remembered_up_to_a_number() {
    let store = temp("most-withheld");
    let kept = Buses::default();
    kept.open_in(&store).unwrap();
    let (m, _) = bus("Sent");
    let _lease = kept.lease(&m);
    kept.withhold(&m.entries[0], "refused");
    for n in 0..MOST_WITHHELD as u64 + 20 {
        let e = Entry {
            path: "Vehicles/X/a.wav".into(),
            size: 1,
            sha256: format!("{n:064x}"),
        };
        kept.withhold(&e, "refused");
    }
    let n = kept.lock().as_ref().unwrap().withheld.len();
    assert_eq!(n, MOST_WITHHELD);
    assert!(kept.is_withheld(&m.entries[0]), "its bus is being sent");
    let _ = std::fs::remove_dir_all(&store);
}

#[test]
fn a_file_comes_whole_though_another_player_sent_a_wrong_piece_of_it() {
    let _turn = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let store = temp("wrong-piece");
    let kept = Buses::default();
    kept.open_in(&store).unwrap();
    let data: Vec<u8> = (0..pieces::PIECE as usize * 2 + 9)
        .map(|n| (n % 251) as u8)
        .collect();
    let e = entry("Vehicles/Pieces/t.dat", &data);
    let piece = |i: u64| {
        let (start, len) = pieces::span(e.size, i);
        &data[start as usize..(start + len) as usize]
    };
    let [one, other] = ["198.51.100.1", "198.51.100.2"].map(|ip| ip.parse().ok());
    let wrong = vec![0u8; piece(0).len()];
    // what anybody sent of it is not sent again
    assert_eq!(kept.put_piece_sent(&e, 0, &wrong, other), Ok(false));
    assert_eq!(kept.missing_pieces(&e, one), [1, 2]);
    assert_eq!(kept.put_piece_sent(&e, 1, piece(1), one), Ok(false));
    assert!(kept.put_piece_sent(&e, 2, piece(2), one).is_err());
    // from then on each sends the whole file
    assert_eq!(kept.missing_pieces(&e, one), [0, 1, 2]);
    assert_eq!(kept.put_piece_sent(&e, 0, piece(0), one), Ok(false));
    assert_eq!(kept.put_piece_sent(&e, 0, &wrong, other), Ok(false));
    assert_eq!(kept.put_piece_sent(&e, 1, piece(1), one), Ok(false));
    assert_eq!(kept.put_piece_sent(&e, 2, piece(2), one), Ok(true));
    assert!(kept.missing_pieces(&e, other).is_empty());
    let _ = std::fs::remove_dir_all(&store);
}
