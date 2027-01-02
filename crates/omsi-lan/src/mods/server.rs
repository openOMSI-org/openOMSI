//! A room owns its listener and every accepted file connection.

use super::*;
use std::cell::Cell;
use std::net::Shutdown;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

/// How long one write may wait for a player who stopped reading (a crashed or frozen game
/// keeps its connection open, and a blocked write would hold the slot for good). Paced
/// pieces are small, so a minute without progress is a dead peer, not a slow one. The
/// handler's reading half is a clone of the same socket, so it shares this timeout.
pub(super) const WRITE_STALL: Duration = Duration::from_secs(60);

/// How long a connection may send nothing at all.
const IDLE: Duration = Duration::from_secs(120);
const GREETING: Duration = Duration::from_secs(60);
/// A body has this long, and a second more for each `BODY_PER_SECOND` bytes of it (a quarter of
/// a 0.5 Mbit/s line: a bus comes over four connections at once).
const BODY: Duration = Duration::from_secs(600);
const BODY_PER_SECOND: u64 = 16 << 10;

/// When what is read now has to be here whole.
pub(super) struct Deadline(Rc<Cell<Instant>>);

impl Deadline {
    fn within(&self, time: Duration) {
        self.0.set(Instant::now() + time);
    }

    pub(super) fn line(&self) {
        self.within(IDLE);
    }

    pub(super) fn body(&self, len: u64) {
        self.within(BODY + Duration::from_secs(len / BODY_PER_SECOND));
    }
}

/// The reading half of a connection, which ends at its `Deadline`.
pub(super) struct Timed {
    stream: TcpStream,
    until: Rc<Cell<Instant>>,
}

impl Timed {
    pub(super) fn greeting(stream: TcpStream) -> (Timed, Deadline) {
        let until = Rc::new(Cell::new(Instant::now() + GREETING));
        let deadline = Deadline(until.clone());
        (Timed { stream, until }, deadline)
    }
}

impl Read for Timed {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let left = self.until.get().saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        self.stream.set_read_timeout(Some(left.min(IDLE)))?;
        self.stream.read(buf)
    }
}

/// The last places are kept for addresses that hold few: a player has about 20 connections at
/// most, and a school or a family behind one address still gets 128.
const LAST_PLACES: usize = 32;
const FEW: usize = 40;

/// Is there a place for one more connection, `from` this address? (Streams of the relay do not
/// say whose they are and count for nobody.)
fn has_place<'a>(open: impl ExactSizeIterator<Item = &'a SocketAddr>, from: SocketAddr) -> bool {
    let free = MAX_CONNECTIONS.saturating_sub(open.len());
    if free == 0 || free > LAST_PLACES {
        return free > 0;
    }
    let Some(source) = omsi_net::source_ip(from) else {
        return true;
    };
    open.filter(|a| omsi_net::source_ip(**a) == Some(source))
        .count()
        < FEW
}

#[derive(Default)]
struct State {
    stopped: AtomicBool,
    connections: Mutex<HashMap<SocketAddr, TcpStream>>,
}

/// Dropping the room's server closes the listener and interrupts existing transfers.
pub struct Server {
    state: Arc<State>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.state.stopped.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        for (_, stream) in self
            .state
            .connections
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain()
        {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

/// Serve only while the caller retains the returned room-owned handle.
pub fn serve(
    listener: TcpListener,
    key: Arc<omsi_net::hostkey::HostKey>,
    args: &ModSource,
) -> Option<Server> {
    serve_with_accept(listener, key, args, TcpListener::accept)
}

fn serve_with_accept(
    listener: TcpListener,
    key: Arc<omsi_net::hostkey::HostKey>,
    args: &ModSource,
    mut accept: impl FnMut(&TcpListener) -> std::io::Result<(TcpStream, SocketAddr)> + Send + 'static,
) -> Option<Server> {
    if omsi_cfg::flags::OMSI_NO_LAN_MODS.is_set() {
        return None;
    }
    let port = listener.local_addr().ok()?.port();
    if let Err(e) = listener.set_nonblocking(true) {
        log::warn!("LAN mods: cannot make the listener interruptible: {e}");
        return None;
    }
    let state = Arc::new(State::default());
    // Fleet manifests are immutable for this session and shared by all request handlers.
    let fleet_cache: Arc<server_fleet::Cache> = Arc::new(Mutex::new(HashMap::new()));
    let fleet_root = args.root.clone();
    upload::open();
    overview::open(args);
    // (made in the background as before; made again without the host's bus once the player
    // stops sharing it, `listing`)
    let ready = {
        let args = args.clone();
        listing::Listing::new(args.bus.is_some(), move |sharing| {
            if SHARE_MAPS.load(Ordering::Relaxed) {
                let list = collect(&args, sharing);
                overview::passes_on(&list.0);
                list
            } else {
                log::info!(
                    "LAN mods: the map is not passed on (share_maps = 0): players need {} installed",
                    args.map
                );
                (
                    Manifest {
                        map: args.map.replace('\\', "/"),
                        bus: String::new(),
                        entries: Vec::new(),
                        allowed_only: true,
                    },
                    Vec::new(),
                )
            }
        })
    };
    ready.current();
    log::info!("LAN mods: serving this session's mods on TCP port {port}");
    let serving = state.clone();
    let worker = std::thread::Builder::new()
        .name("lan-mods".into())
        .spawn(move || {
            while !serving.stopped.load(Ordering::Acquire) {
                let stream = match accept(&listener) {
                    Ok((stream, _)) => stream,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(20));
                        continue;
                    }
                    Err(e) => {
                        log::warn!("LAN mods: accept failed: {e}");
                        std::thread::sleep(Duration::from_millis(20));
                        continue;
                    }
                };
                if serving.stopped.load(Ordering::Acquire) {
                    break;
                }
                let Ok(peer) = stream.peer_addr() else {
                    continue;
                };
                let Ok(socket) = stream.try_clone() else {
                    continue;
                };
                // Accepted sockets must remain blocking on platforms that inherit the flag.
                if stream.set_nonblocking(false).is_err() {
                    continue;
                }
                {
                    let mut connections = serving
                        .connections
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    if !has_place(connections.keys(), peer) {
                        log::info!(
                            "LAN mods: {} connections open already; try again later",
                            connections.len()
                        );
                        let mut stream = stream;
                        stream
                            .set_write_timeout(Some(Duration::from_millis(100)))
                            .ok();
                        let _ = stream.write_all(b"ERR busy\n");
                        continue;
                    }
                    connections.insert(peer, socket);
                }
                let (ready, key, state, fleet_cache, root) = (
                    ready.clone(),
                    key.clone(),
                    serving.clone(),
                    fleet_cache.clone(),
                    fleet_root.clone(),
                );
                let spawned = std::thread::Builder::new()
                    .name("lan-mods-conn".into())
                    .spawn(move || {
                        if let Err(e) =
                            handle(stream, &key, &ready, &state.stopped, &fleet_cache, &root)
                        {
                            log::info!("LAN mods: connection from {peer} ended: {e}");
                        }
                        state
                            .connections
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .remove(&peer);
                    });
                if spawned.is_err() {
                    serving
                        .connections
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(&peer);
                }
            }
        })
        .ok()?;
    Some(Server {
        state,
        worker: Some(worker),
    })
}

#[cfg(test)]
#[path = "server_tests.rs"]
mod tests;
