//! Measures the host's relay on this machine alone: `n` players join a session hosted in this
//! process and drive; each notes how long the others' states took to reach it through the host.
//!   OMSI_NO_BRIDGE=1 cargo run --release -p omsi-net --example relay_bench -- 64 20 400 15 24000
//! Arguments: players, seconds measured, script variables per bus, metres between two players,
//! bytes of the names of a bus's variables, then `asleep` for a host that only passes on at
//! its steps (a game with a window).
use omsi_net::{FLAG_VEHICLE, LanSession, Pose, WorldInfo, var_schema};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

const HOST_HZ: f64 = 60.0;
const JOIN_EVERY: Duration = Duration::from_millis(80);
const TABLE: u32 = 0x0B5E_0001;

struct Client {
    lan: LanSession,
    pose: Pose,
    floats: Vec<f32>,
    last: Instant,
    /// The newest state heard of each player, by the moment it was sent (ms).
    heard: HashMap<u32, f64>,
}

#[derive(Default)]
struct Heard {
    latency_us: Vec<u32>,
    states: u64,
    bytes: u64,
}

struct Warnings(AtomicU64);

impl log::Log for Warnings {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Warn
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            self.0.fetch_add(1, Relaxed);
            eprintln!("{}", r.args());
        }
    }
    fn flush(&self) {}
}

static WARNINGS: Warnings = Warnings(AtomicU64::new(0));

fn percentile(sorted: &[u32], p: f64) -> f64 {
    if sorted.is_empty() {
        return f64::NAN;
    }
    sorted[((sorted.len() - 1) as f64 * p).round() as usize] as f64 / 1000.0
}

fn main() {
    assert!(
        std::env::var_os("OMSI_NO_BRIDGE").is_some(),
        "set OMSI_NO_BRIDGE=1: this measurement stays on this machine"
    );
    let mut args = std::env::args().skip(1);
    let mut arg = |default: f64| args.next().and_then(|s| s.parse().ok()).unwrap_or(default);
    let (n, secs, vars, apart, names) = (
        arg(64.0) as usize,
        arg(20.0),
        arg(400.0) as usize,
        arg(15.0),
        arg(24000.0) as usize,
    );
    let names = var_schema::Schema {
        floats: (0..names / 14)
            .map(|i| format!("variable_{i:04}"))
            .collect(),
        ..Default::default()
    };
    let names = Arc::new((names.table_hash(), names.encode().unwrap_or_default()));
    let asleep = std::env::args().any(|a| a == "asleep");
    let _ = log::set_logger(&WARNINGS).map(|()| log::set_max_level(log::LevelFilter::Warn));

    let t0 = Instant::now();
    let stop = Arc::new(AtomicBool::new(false));
    let measuring = Arc::new(AtomicBool::new(false));
    let (port_tx, port_rx) = mpsc::channel();
    let host = std::thread::spawn({
        let (stop, measuring) = (stop.clone(), measuring.clone());
        move || {
            let mut lan = LanSession::host(0, "bench", WorldInfo::default(), true).expect("host");
            lan.set_peer_limit(n);
            port_tx
                .send(lan.local_addr().expect("port").port())
                .unwrap();
            let step = Duration::from_secs_f64(1.0 / HOST_HZ);
            let (mut ticks, mut sent, mut next) = (Vec::new(), None, Instant::now());
            while !stop.load(Relaxed) {
                let began = Instant::now();
                lan.tick(step.as_secs_f32(), &Pose::default());
                if measuring.load(Relaxed) {
                    ticks.push(began.elapsed().as_micros() as u32);
                    sent.get_or_insert((began, lan.sent()));
                }
                next += step;
                let wait = next.saturating_duration_since(Instant::now());
                if asleep {
                    std::thread::sleep(wait);
                } else {
                    lan.sleep(wait);
                }
            }
            let (since, before) = sent.unwrap_or((Instant::now(), lan.sent()));
            (
                ticks,
                (lan.sent() - before) as f64 / since.elapsed().as_secs_f64(),
            )
        }
    });
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port_rx.recv().expect("host port")));

    let threads = n.clamp(1, 8);
    let joined = Arc::new(AtomicU64::new(0));
    let workers: Vec<_> = (0..threads)
        .map(|k| {
            let (stop, measuring, joined) = (stop.clone(), measuring.clone(), joined.clone());
            let names = names.clone();
            std::thread::spawn(move || {
                let mine: Vec<usize> = (0..n).filter(|i| i % threads == k).collect();
                let mut clients: Vec<Client> = Vec::new();
                let mut heard = Heard::default();
                let ids: Vec<u16> = (0..vars as u16).collect();
                while !stop.load(Relaxed) {
                    if let Some(&i) = mine.get(clients.len())
                        && t0.elapsed() >= JOIN_EVERY * i as u32
                    {
                        let name = format!("bot{i:02}");
                        let lan =
                            LanSession::join_addr(vec![addr], None, &name, WorldInfo::default())
                                .expect("join");
                        clients.push(Client {
                            lan,
                            pose: Pose {
                                name,
                                bus: "Vehicles/MAN_SD200/MAN_SD80.bus".into(),
                                length: 12.0,
                                width: 2.5,
                                height: 3.0,
                                y: apart * i as f64,
                                speed_kmh: 40.0,
                                flags: FLAG_VEHICLE,
                                doors: vec![0.0; 3],
                                suspension: vec![0.0; 4],
                                lamps: vec![0.0; 24],
                                values: vec![0.0; 12],
                                ..Default::default()
                            },
                            floats: vec![0.0; vars],
                            last: Instant::now(),
                            heard: HashMap::new(),
                        });
                    }
                    let record = measuring.load(Relaxed);
                    for c in &mut clients {
                        let now = Instant::now();
                        let dt = now.duration_since(c.last).as_secs_f32();
                        c.last = now;
                        // one metre a millisecond: where a bus is says when its state left
                        c.pose.x = now.duration_since(t0).as_secs_f64() * 1000.0;
                        let before = c.lan.received;
                        c.lan.tick(dt, &c.pose);
                        if vars > 0 && c.lan.connected {
                            // a tenth of them change at every sending, as a driven bus's do
                            for v in c.floats.iter_mut().step_by(10) {
                                *v = c.pose.x as f32;
                            }
                            c.lan.send_vars(TABLE, &ids, &c.floats, &[], &[], dt);
                        }
                        if names.1.len() > 1 && c.lan.connected {
                            c.lan.send_var_schema(names.0, &names.1, dt);
                        }
                        let _ = (c.lan.take_events(), c.lan.take_vars(), c.lan.take_world());
                        c.lan.take_var_schemas();
                        if record {
                            heard.bytes += c.lan.received - before;
                        }
                        for p in c.lan.peers() {
                            let newest = c.heard.entry(p.pose.id).or_insert(0.0);
                            for (at, s) in p.history.iter().filter(|(_, s)| s.x > 0.0) {
                                if s.x > *newest {
                                    *newest = s.x;
                                    if record {
                                        let arrived = at.duration_since(t0).as_secs_f64() * 1e6;
                                        heard
                                            .latency_us
                                            .push((arrived - s.x * 1000.0).max(0.0) as u32);
                                        heard.states += 1;
                                    }
                                }
                            }
                        }
                    }
                    let connected = clients.iter().filter(|c| c.lan.connected).count();
                    if connected == mine.len() && clients.len() == mine.len() {
                        joined.fetch_or(1 << k, Relaxed);
                    }
                    std::thread::sleep(Duration::from_micros(300));
                }
                for c in &clients {
                    c.lan.leave();
                }
                heard
            })
        })
        .collect();

    let all = (1u64 << threads) - 1;
    let deadline = Instant::now() + JOIN_EVERY * n as u32 + Duration::from_secs(20);
    while joined.load(Relaxed) != all {
        assert!(Instant::now() < deadline, "not every player could join");
        std::thread::sleep(Duration::from_millis(50));
    }
    // everybody has heard of everybody, and the hellos are over
    std::thread::sleep(Duration::from_secs(3));
    let warned = WARNINGS.0.load(Relaxed);
    measuring.store(true, Relaxed);
    let began = Instant::now();
    std::thread::sleep(Duration::from_secs_f64(secs));
    measuring.store(false, Relaxed);
    let measured = began.elapsed().as_secs_f64();
    stop.store(true, Relaxed);

    let mut all = Heard::default();
    for w in workers {
        let h = w.join().expect("players");
        all.latency_us.extend(h.latency_us);
        all.states += h.states;
        all.bytes += h.bytes;
    }
    let (mut ticks, host_bytes) = host.join().expect("host");
    all.latency_us.sort_unstable();
    ticks.sort_unstable();
    // (of players more than 650 m apart the host passes on one state in five)
    let pairs = n * n.saturating_sub(1);
    let near = (0..n)
        .flat_map(|i| (0..n).map(move |j| i.abs_diff(j)))
        .filter(|d| *d > 0 && *d as f64 * apart <= 650.0)
        .count();
    let expected = 20.0 * measured * (near as f64 + (pairs - near) as f64 / 5.0);
    let l = &all.latency_us;
    println!(
        "players {n}, {measured:.0} s, {vars} variables a bus, {apart} m apart ({near} of {pairs} pairs within 650 m), names {} bytes",
        names.1.len()
    );
    println!(
        "state latency through the host (ms): median {:.2}, p90 {:.2}, p99 {:.2}, worst {:.2}",
        percentile(l, 0.5),
        percentile(l, 0.9),
        percentile(l, 0.99),
        percentile(l, 1.0)
    );
    println!(
        "states delivered: {:.1} % of {expected:.0} due",
        100.0 * all.states as f64 / expected
    );
    println!(
        "host step (ms): median {:.2}, p99 {:.2}, worst {:.2}; steps a second {:.1}",
        percentile(&ticks, 0.5),
        percentile(&ticks, 0.99),
        percentile(&ticks, 1.0),
        ticks.len() as f64 / measured
    );
    println!(
        "host sends {:.2} MB/s; a player receives {:.1} kB/s",
        host_bytes / 1e6,
        all.bytes as f64 / measured / n as f64 / 1e3
    );
    println!(
        "warnings while measuring: {}",
        WARNINGS.0.load(Relaxed) - warned
    );
}
