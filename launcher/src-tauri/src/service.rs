//! The game program as the launcher's helper (`openomsi --launcher-service`, no window): the
//! bus preview drawn by the game's own renderer, as the game's launcher window draws it, and
//! the city map with a trip's route read the way the navigator reads it. Started once, on the
//! first request, and again if it ended; requests carry a number and the answers find their
//! request by it, so a map being read does not hold up the pictures.

use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Pending = Arc<Mutex<HashMap<u64, Sender<(Value, Vec<u8>)>>>>;

/// The helper sends JPEG previews and map data. Leave room for large maps, but
/// reject malformed multi-gigabyte replies before allocating their buffers.
const MAX_REPLY_BYTES: u64 = 256 << 20;

fn receive(
    pending: &Pending,
    id: u64,
    rx: Receiver<(Value, Vec<u8>)>,
    wait: Duration,
) -> Result<(Value, Vec<u8>), String> {
    let result = rx.recv_timeout(wait);
    if result.is_err() {
        // The helper may still be decoding a bus after the UI has moved on.
        // Never retain an unanswered sender for the remainder of its lifetime.
        pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
    }
    result.map_err(|_| "the preview helper did not answer".to_string())
}

struct Running {
    child: Child,
    stdin: ChildStdin,
    pending: Pending,
}

static SERVICE: Mutex<Option<Running>> = Mutex::new(None);
static NEXT: AtomicU64 = AtomicU64::new(1);
static LOOK: Mutex<Option<Value>> = Mutex::new(None);
static PLAYING: AtomicBool = AtomicBool::new(false);
static RELEASED: Mutex<Option<Instant>> = Mutex::new(None);
/// When a map was last asked for; none once the service has let go of it.
static MAP_USED: Mutex<Option<Instant>> = Mutex::new(None);
/// The service forgets a map nobody has asked for this long: the page keeps its last picture
/// of it, and the service reads it again for the next.
const FORGET_MAP_AFTER: Duration = Duration::from_secs(90);

/// Let the service's map go once it has stood unused (`FORGET_MAP_AFTER`).
pub fn forget_unused_map() {
    let mut s = SERVICE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(r) = s.as_mut() else { return };
    let mut used = MAP_USED.lock().unwrap_or_else(|e| e.into_inner());
    let answered = r
        .pending
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_empty();
    if answered && used.is_some_and(|t| t.elapsed() >= FORGET_MAP_AFTER) {
        let _ = writeln!(r.stdin, "{}", json!({ "cmd": "forget_map", "id": 0 }));
        let _ = r.stdin.flush();
        *used = None;
    }
}

fn start() -> Result<Running, String> {
    let game = omsi_launcher_lib::game_binary().ok_or("the game program was not found")?;
    let log = std::fs::File::create(omsi_launcher_lib::data_dir().join("launcher-service.log"))
        .map_err(|e| e.to_string())?;
    let mut child = Command::new(&game)
        .arg("--launcher-service")
        .env("RUST_LOG", "info")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::from(log))
        .spawn()
        .map_err(|e| format!("starting {}: {e}", game.display()))?;
    let stdin = child.stdin.take().ok_or("no stdin")?;
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let pending: Pending = Arc::default();
    let p = pending.clone();
    std::thread::Builder::new()
        .name("launcher service".into())
        .spawn(move || {
            let mut r = BufReader::new(stdout);
            let mut line = String::new();
            loop {
                line.clear();
                if r.read_line(&mut line).unwrap_or(0) == 0 {
                    break;
                }
                let Ok(head) = serde_json::from_str::<Value>(line.trim()) else { continue };
                let len = head.get("len").and_then(Value::as_u64).unwrap_or(0);
                let id = head.get("id").and_then(Value::as_u64).unwrap_or(0);
                if len > MAX_REPLY_BYTES {
                    // Keep stream framing without holding a gigantic allocation.
                    let copied = std::io::copy(&mut (&mut r).take(len), &mut std::io::sink());
                    if copied.ok() != Some(len) {
                        break;
                    }
                    if let Some(tx) = p.lock().unwrap_or_else(|e| e.into_inner()).remove(&id) {
                        let _ = tx.send((json!({"ok": false, "error": "preview response exceeded the size limit"}), Vec::new()));
                    }
                    continue;
                }
                let mut body = vec![0u8; len as usize];
                if r.read_exact(&mut body).is_err() {
                    break;
                }
                if let Some(tx) = p.lock().unwrap_or_else(|e| e.into_inner()).remove(&id) {
                    let _ = tx.send((head, body));
                }
            }
            // (the service ended: whoever still waits hears it at once)
            p.lock().unwrap_or_else(|e| e.into_inner()).clear();
        })
        .map_err(|e| e.to_string())?;
    omsi_launcher_lib::log_to_file(&format!("launcher service started: {}", game.display()));
    Ok(Running {
        child,
        stdin,
        pending,
    })
}

/// Controllers nobody holds need no service to let them go, and a look at them that is only
/// for an idle launcher (`idle`) leaves them to the game that has started meanwhile.
fn pads_can_wait(req: &Value, running: bool, playing: bool) -> bool {
    req["cmd"] == "pads" && (req["op"] == "release" && !running || req["idle"] == true && playing)
}

/// Ask the service; its answer and the bytes after it.
pub fn ask(mut req: Value, wait: Duration) -> Result<(Value, Vec<u8>), String> {
    let look = req.get("cmd").and_then(Value::as_str) == Some("look");
    let drawing = matches!(
        req.get("cmd").and_then(Value::as_str),
        Some("look" | "warm" | "frame")
    );
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    req["id"] = json!(id);
    let (tx, rx) = channel();
    let pending = {
        let mut s = SERVICE.lock().unwrap_or_else(|e| e.into_inner());
        if drawing && PLAYING.load(Ordering::Relaxed) {
            if look {
                *LOOK.lock().unwrap_or_else(|e| e.into_inner()) = Some(req);
            }
            return Ok((
                json!({ "ok": true, "busy": false, "failed": false, "moving": false, "picture": true }),
                Vec::new(),
            ));
        }
        if s.as_mut()
            .is_some_and(|r| r.child.try_wait().ok().flatten().is_some())
        {
            *s = None;
        }
        if pads_can_wait(&req, s.is_some(), PLAYING.load(Ordering::Relaxed)) {
            return Ok((json!({ "ok": true, "connected": [] }), Vec::new()));
        }
        if s.is_none() {
            let mut r = start()?;
            if let Some(last) = LOOK.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                let _ = writeln!(r.stdin, "{last}");
            }
            *s = Some(r);
        }
        if look {
            *LOOK.lock().unwrap_or_else(|e| e.into_inner()) = Some(req.clone());
        }
        let r = s.as_mut().unwrap();
        if matches!(
            req.get("cmd").and_then(Value::as_str),
            Some("map" | "map_ground")
        ) {
            *MAP_USED.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        }
        r.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, tx);
        if writeln!(r.stdin, "{req}")
            .and_then(|_| r.stdin.flush())
            .is_err()
        {
            r.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            *s = None;
            return Err("the preview helper ended".into());
        }
        r.pending.clone()
    };
    let (head, body) = receive(&pending, id, rx, wait)?;
    if head.get("ok").and_then(Value::as_bool) == Some(false) {
        return Err(head
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("the preview helper failed")
            .to_string());
    }
    Ok((head, body))
}

/// End the service with the launcher.
pub fn stop() {
    if let Some(mut r) = SERVICE.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = writeln!(r.stdin, "{}", json!({ "cmd": "quit" }));
        let _ = r.stdin.flush();
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(500) && matches!(r.child.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(20));
        }
        end(&mut r.child);
    }
}

/// Kill the service if it has not ended. One ended while it placed a bus's preview leaves
/// that bus marked as the one it was placing, which its next start takes for a preview that
/// hung it and leaves out for good: a big bus that takes seconds to read (the EN92, the
/// GN92) lost its preview whenever the launcher was closed or a game started meanwhile.
/// The launcher ended it, so the mark is no news and goes.
fn end(child: &mut Child) {
    if matches!(child.try_wait(), Ok(None)) {
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_file(
            omsi_launcher_lib::data_dir()
                .join(format!("showroom-placing-{}.txt", omsi_platform::VERSION)),
        );
    }
}

pub fn no_game_since(asked: Instant) {
    let _s = SERVICE.lock().unwrap_or_else(|e| e.into_inner());
    if RELEASED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_none_or(|t| t < asked)
    {
        PLAYING.store(false, Ordering::Relaxed);
    }
}

pub fn release() {
    let mut s = SERVICE.lock().unwrap_or_else(|e| e.into_inner());
    PLAYING.store(true, Ordering::Relaxed);
    *RELEASED.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    let Some(mut r) = s.take() else { return };
    drop(s);
    std::thread::spawn(move || {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(10)
            && !r
                .pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_empty()
        {
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = writeln!(r.stdin, "{}", json!({ "cmd": "quit" }));
        let _ = r.stdin.flush();
        while t.elapsed() < Duration::from_secs(20) && matches!(r.child.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(50));
        }
        end(&mut r.child);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_look_at_the_controllers_leaves_them_to_the_game() {
        let look = json!({ "cmd": "pads", "op": "state", "off": [], "idle": true });
        assert!(pads_can_wait(&look, false, true) && pads_can_wait(&look, true, true));
        assert!(!pads_can_wait(&look, false, false));
        // (the Controls page reads them while a game runs too)
        let page = json!({ "cmd": "pads", "op": "state", "off": [], "idle": false });
        assert!(!pads_can_wait(&page, false, true));
        let release = json!({ "cmd": "pads", "op": "release" });
        assert!(pads_can_wait(&release, false, true));
        assert!(!pads_can_wait(&release, true, true));
    }

    #[test]
    fn expired_preview_request_does_not_keep_pending_sender() {
        let pending: Pending = Arc::default();
        let (tx, rx) = channel();
        pending.lock().unwrap().insert(7, tx);
        assert!(receive(&pending, 7, rx, Duration::ZERO).is_err());
        assert!(pending.lock().unwrap().is_empty());
    }

    #[test]
    fn reply_can_arrive_before_timeout() {
        let pending: Pending = Arc::default();
        let (tx, rx) = channel();
        tx.send((json!({"ok": true}), vec![1, 2, 3])).unwrap();
        let (head, bytes) = receive(&pending, 7, rx, Duration::ZERO).unwrap();
        assert_eq!(head["ok"], true);
        assert_eq!(bytes, vec![1, 2, 3]);
    }
}
