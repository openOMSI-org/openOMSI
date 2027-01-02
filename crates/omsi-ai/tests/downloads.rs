mod support;

use omsi_ai::download::{Downloads, Item, Progress, State};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use support::{Answer, Mock, Seen, answer, mock};

const SIZE: usize = 700_000;

fn content() -> Vec<u8> {
    (0..SIZE).map(|i| (i * 7 % 251) as u8).collect()
}

fn item(name: &str, server: &Mock) -> Item {
    let dir = std::env::temp_dir().join(format!("omsi-ai-dl-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    Item {
        url: format!("{}/model.gguf", server.address),
        size: SIZE as u64,
        sha256: Sha256::digest(content())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
        to: dir.join("model.gguf"),
    }
}

fn part(item: &Item) -> PathBuf {
    item.to.with_file_name("model.gguf.part")
}

fn ranged(seen: &Seen) -> Answer {
    let from = seen
        .headers
        .get("range")
        .and_then(|r| r.strip_prefix("bytes=")?.strip_suffix('-')?.parse().ok());
    match from {
        Some(from) => {
            let mut a = answer(206, content()[from..].to_vec());
            let range = format!("bytes {from}-{}/{SIZE}", SIZE - 1);
            a.headers.push(("content-range", range));
            a
        }
        None => answer(200, content()),
    }
}

fn settled(all: &Downloads, item: &Item) -> Progress {
    let since = Instant::now();
    loop {
        let now = all.progress("m", item, item.to.is_file());
        if !matches!(now.state, State::Running | State::Checking) {
            return now;
        }
        assert!(since.elapsed() < Duration::from_secs(20), "{now:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn clean(item: &Item) {
    std::fs::remove_dir_all(item.to.parent().unwrap()).unwrap();
}

#[test]
fn a_file_is_fetched_checked_and_removed() {
    let server = mock(ranged);
    let item = item("whole", &server);
    let all = Downloads::default();
    assert_eq!(all.progress("m", &item, false).state, State::Absent);
    assert!(server.seen.lock().unwrap().is_empty());
    all.start("m", item.clone(), None).unwrap();
    assert_eq!(settled(&all, &item).state, State::Done);
    assert_eq!(std::fs::read(&item.to).unwrap(), content());
    assert!(!part(&item).exists());
    all.remove("m", &item).unwrap();
    assert!(!item.to.exists());
    assert_eq!(all.progress("m", &item, false).state, State::Absent);
    clean(&item);
}

#[test]
fn a_download_goes_on_where_an_earlier_one_stopped() {
    let server = mock(ranged);
    let item = item("resume", &server);
    std::fs::create_dir_all(item.to.parent().unwrap()).unwrap();
    std::fs::write(part(&item), &content()[..300_000]).unwrap();
    let all = Downloads::default();
    let before = all.progress("m", &item, false);
    assert_eq!((before.state, before.bytes), (State::Paused, 300_000));
    all.start("m", item.clone(), None).unwrap();
    assert_eq!(settled(&all, &item).state, State::Done);
    assert_eq!(std::fs::read(&item.to).unwrap(), content());
    assert_eq!(
        server.seen.lock().unwrap()[0].headers["range"],
        "bytes=300000-"
    );
    clean(&item);
}

#[test]
fn a_server_without_ranges_and_a_dropped_line_still_give_the_right_file() {
    let calls = AtomicUsize::new(0);
    let server = mock(move |_| {
        let mut a = answer(200, content());
        if calls.fetch_add(1, Ordering::SeqCst) == 0 {
            a.cut = Some(250_000);
        }
        a
    });
    let item = item("dropped", &server);
    let all = Downloads::default();
    all.start("m", item.clone(), None).unwrap();
    assert_eq!(settled(&all, &item).state, State::Done);
    assert_eq!(std::fs::read(&item.to).unwrap(), content());
    assert_eq!(server.seen.lock().unwrap().len(), 2);
    clean(&item);
}

#[test]
fn a_file_with_another_hash_is_thrown_away() {
    let server = mock(|_| answer(200, vec![0; SIZE]));
    let item = item("hash", &server);
    let all = Downloads::default();
    all.start("m", item.clone(), None).unwrap();
    let end = settled(&all, &item);
    assert_eq!(end.state, State::Failed);
    assert!(end.error.unwrap().contains("not the expected one"));
    assert!(!item.to.exists() && !part(&item).exists());
    clean(&item);
}

#[test]
fn a_running_download_can_be_paused_and_dropped() {
    let server = mock(|_| {
        let mut a = answer(200, content());
        a.cut = Some(1000);
        a
    });
    let item = item("pause", &server);
    let all = Downloads::default();
    all.start("m", item.clone(), None).unwrap();
    while std::fs::metadata(part(&item)).map_or(0, |m| m.len()) == 0 {
        std::thread::sleep(Duration::from_millis(5));
    }
    all.pause("m");
    assert_eq!(settled(&all, &item).state, State::Paused);
    all.start("m", item.clone(), None).unwrap();
    all.remove("m", &item).unwrap();
    assert_eq!(settled(&all, &item).state, State::Absent);
    assert!(!part(&item).exists() && !item.to.exists());
    clean(&item);
}

#[test]
fn a_finish_that_fails_is_a_failed_download() {
    let server = mock(ranged);
    let item = item("finish", &server);
    let all = Downloads::default();
    let finish = |_: &std::path::Path| Err(omsi_ai::AiError::Setup("no".into()));
    all.start("m", item.clone(), Some(finish)).unwrap();
    assert_eq!(settled(&all, &item).error.as_deref(), Some("no"));
    clean(&item);
}
