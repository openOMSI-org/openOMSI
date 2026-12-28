//! How fast mods go out. All transfers of this process share one limit
//! (`OMSI_MOD_UPLOAD_KIB_PER_SEC`), and below it the speed follows the line: the players'
//! answers to the traffic's datagrams tell when the way to them grows longer than it is at
//! best, which is what a line that is being filled does before the game stutters. Then the
//! mods slow down at once, and speed up again little by little.
//!
//! There is a share for everything that goes out, held back when the way to *every* player
//! grows longer (this machine's own line is full), and one for each address, held back when
//! only the way to that player does (theirs is): one bad connection slows nobody else.
//!
//! A player's game does the same with the bus it sends to the host, by what the host tells it
//! of the way (`omsi_net::ping`).

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const DEFAULT_KIB_PER_SEC: u64 = 10240;
/// The least of any share (bytes/s): a game gives a host up that sends less than 1 MiB in a
/// minute of waiting (`paced`).
const LEAST: f64 = 256.0 * 1024.0;
/// With players in the session a share starts at this part of the limit.
const START: f64 = 0.125;
/// Looked at this often (s).
const EVERY: f64 = 0.5;
/// The way longer than at best (s): from here on slower, and up to here faster again.
const FULL: f64 = 0.1;
const FREE: f64 = 0.05;
const SLOWER: f64 = 0.5;
const FASTER: f64 = 1.05;
/// And this little at a time around the speed that filled the line the last time.
const CAREFUL: f64 = 1.01;
const AROUND: std::ops::Range<f64> = 0.8..1.1;
/// After slowing down the line gets this long (s) to empty before the next step.
const DRAIN: f64 = 1.0;
/// What can wait (`SecureWriter::unhurried`) gets this part of what goes out.
const UNHURRIED: f64 = 0.5;

/// Bytes a second, handed out in turn.
struct Pacer {
    next: Instant,
    bytes_per_second: f64,
}

impl Pacer {
    fn new(now: Instant, bytes_per_second: f64) -> Pacer {
        Pacer {
            next: now,
            bytes_per_second,
        }
    }

    fn reserve(&mut self, now: Instant, bytes: usize) -> Duration {
        let start = self.next.max(now);
        self.next = start + Duration::from_secs_f64(bytes as f64 / self.bytes_per_second);
        start.duration_since(now)
    }
}

/// A pacer whose speed follows a line.
struct Share {
    pacer: Pacer,
    /// Bytes handed out since the last look.
    used: f64,
    looked: Instant,
    slowed: Option<Instant>,
    /// The speed that filled the line the last time.
    filled_at: Option<f64>,
}

impl Share {
    fn new(now: Instant, speed: f64) -> Share {
        Share {
            pacer: Pacer::new(now, speed),
            used: 0.0,
            looked: now,
            slowed: None,
            filled_at: None,
        }
    }

    /// The way takes `extra` seconds longer than at best (`None`: nothing heard, so nothing
    /// is changed).
    fn follow(&mut self, now: Instant, extra: Option<f64>, limit: f64) {
        let passed = now.duration_since(self.looked).as_secs_f64();
        if passed < EVERY {
            return;
        }
        let speed = self.pacer.bytes_per_second;
        let used = std::mem::take(&mut self.used);
        self.looked = now;
        // (a line that is full without the mods is not theirs to empty, and a speed nobody
        // used proves nothing about it)
        if used == 0.0 {
            return;
        }
        let tried = used >= speed * passed * 0.4;
        let least = LEAST.min(limit);
        match extra {
            Some(x) if x > FULL => {
                let drained = self
                    .slowed
                    .is_none_or(|t| now.duration_since(t).as_secs_f64() >= DRAIN);
                if drained {
                    self.pacer.bytes_per_second = (speed * SLOWER).max(least);
                    self.slowed = Some(now);
                    self.filled_at = Some(speed);
                }
            }
            Some(x) if x < FREE && tried => {
                let near = self
                    .filled_at
                    .is_some_and(|f| AROUND.contains(&(speed / f)));
                let step = if near { CAREFUL } else { FASTER };
                self.pacer.bytes_per_second = (speed * step).min(limit);
            }
            _ => {}
        }
    }
}

/// The least of the ways' extra lengths: a line several players share is full when it takes
/// longer to all of them.
fn shared(ways: impl Iterator<Item = Option<f64>>) -> Option<f64> {
    ways.flatten().reduce(f64::min)
}

struct Line {
    limit: f64,
    /// Everything that goes out; the whole limit while nobody plays.
    all: Share,
    unhurried: Pacer,
    playing: bool,
    each: HashMap<IpAddr, Share>,
}

impl Line {
    fn new(now: Instant, limit: f64) -> Line {
        Line {
            limit,
            all: Share::new(now, limit),
            unhurried: Pacer::new(now, limit * UNHURRIED),
            playing: false,
            each: HashMap::new(),
        }
    }

    /// `ways`: each player who answers, and how much longer than at best the way there takes.
    fn follow(&mut self, now: Instant, ways: &[(IpAddr, Option<f64>)]) {
        let start = (self.limit * START).max(LEAST).min(self.limit);
        if self.playing != !ways.is_empty() {
            self.playing = !ways.is_empty();
            let speed = if self.playing { start } else { self.limit };
            self.all = Share::new(now, speed);
        }
        self.each.retain(|ip, _| ways.iter().any(|w| w.0 == *ip));
        for (ip, _) in ways {
            self.each
                .entry(*ip)
                .or_insert_with(|| Share::new(now, start));
        }
        let limit = self.limit;
        self.all
            .follow(now, shared(ways.iter().map(|w| w.1)), limit);
        for (ip, share) in &mut self.each {
            let here = ways.iter().filter(|w| w.0 == *ip).map(|w| w.1);
            share.follow(now, shared(here), limit);
        }
        self.unhurried.bytes_per_second = self.all.pacer.bytes_per_second * UNHURRIED;
    }

    /// How long to wait before `bytes` go to `to`.
    fn reserve(&mut self, now: Instant, bytes: usize, to: Option<IpAddr>, waits: bool) -> Duration {
        let mut wait = Duration::ZERO;
        if waits {
            wait = self.unhurried.reserve(now, bytes);
        }
        for share in to
            .and_then(|ip| self.each.get_mut(&ip))
            .into_iter()
            .chain([&mut self.all])
        {
            share.used += bytes as f64;
            wait = wait.max(share.pacer.reserve(now, bytes));
        }
        wait
    }
}

fn limit(value: Option<&str>) -> u64 {
    match value.and_then(|v| v.parse::<u64>().ok()) {
        Some(0) => 0,
        Some(rate) => rate.clamp(64, 1024 * 1024),
        None => DEFAULT_KIB_PER_SEC,
    }
}

/// `None`: no limit.
fn line() -> Option<&'static Mutex<Line>> {
    static LINE: OnceLock<Option<Mutex<Line>>> = OnceLock::new();
    LINE.get_or_init(|| {
        let configured = omsi_cfg::flags::OMSI_MOD_UPLOAD_KIB_PER_SEC.live_var().ok();
        let rate = limit(configured.as_deref());
        if rate == 0 {
            return None;
        }
        log::info!("LAN: aggregate mod upload limit: {rate} KiB/s, less while the line is full");
        Some(Mutex::new(Line::new(Instant::now(), rate as f64 * 1024.0)))
    })
    .as_ref()
}

/// Wait until `bytes` may go out to `to`; `waits`: it can wait for what cannot.
pub(super) fn pace(bytes: usize, to: Option<IpAddr>, waits: bool) {
    transfer(to);
    let Some(line) = line() else { return };
    let wait = {
        let mut line = line.lock().unwrap_or_else(|e| e.into_inner());
        line.reserve(Instant::now(), bytes, to, waits)
    };
    // Never hold the global lock while sleeping or writing to a socket.
    if !wait.is_zero() {
        std::thread::sleep(wait);
    }
}

/// Mods went to or came from an address this lately (s): its line is filled by them.
const BUSY: f64 = 10.0;
static TRANSFERS: Mutex<Vec<(IpAddr, Instant)>> = Mutex::new(Vec::new());

/// Mods go to `ip` or come from it now.
pub(super) fn transfer(ip: Option<IpAddr>) {
    let Some(ip) = ip else { return };
    let mut all = TRANSFERS.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|(other, at)| *other != ip && at.elapsed().as_secs_f64() < BUSY);
    all.push((ip, Instant::now()));
}

/// A step of a frame: the speed follows the way to the players (a host's), or to the host (a
/// player's, whose own bus goes there).
pub fn follow(lan: &mut omsi_net::LanSession) {
    if lan.role == omsi_net::Role::Host {
        let all = TRANSFERS.lock().unwrap_or_else(|e| e.into_inner());
        let busy = all
            .iter()
            .filter(|(_, at)| at.elapsed().as_secs_f64() < BUSY)
            .map(|(ip, _)| *ip)
            .collect();
        drop(all);
        lan.set_busy(busy);
    }
    if let Some(line) = line() {
        let ways = lan.ways();
        let mut line = line.lock().unwrap_or_else(|e| e.into_inner());
        line.follow(Instant::now(), &ways);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KIB: f64 = 1024.0;

    #[test]
    fn the_budget_is_shared_and_does_not_bank_idle_credit() {
        let now = Instant::now();
        let mut pacer = Pacer::new(now, KIB);
        assert_eq!(pacer.reserve(now, 512), Duration::ZERO);
        assert_eq!(pacer.reserve(now, 512), Duration::from_millis(500));
        assert_eq!(pacer.reserve(now, 512), Duration::from_secs(1));
        let later = now + Duration::from_secs(10);
        assert_eq!(pacer.reserve(later, 512), Duration::ZERO);
        assert_eq!(pacer.reserve(later, 512), Duration::from_millis(500));
    }

    #[test]
    fn the_limit_has_safe_defaults_and_an_explicit_unlimited_mode() {
        assert_eq!(limit(None), 10240);
        assert_eq!(limit(Some("invalid")), 10240);
        assert_eq!(limit(Some("0")), 0);
        assert_eq!(limit(Some("1")), 64);
        assert_eq!(limit(Some("256")), 256);
    }

    /// Transfers that always have more to send, over a host's line of `up` bytes/s and each
    /// player's of `down`: the longest way in the first five seconds and after them (s), and
    /// what each player got a second.
    fn play(up: f64, down: &[f64], seconds: usize) -> (f64, f64, Vec<f64>) {
        let start = Instant::now();
        let mut line = Line::new(start, 10240.0 * KIB);
        let ip = |i: usize| IpAddr::from([10, 0, 0, i as u8 + 1]);
        let n = down.len();
        let (mut full, mut queue) = (0.0f64, vec![0.0f64; n]);
        let mut busy = vec![start; n];
        let mut ways: Vec<_> = (0..n).map(|i| (ip(i), Some(0.0))).collect();
        let (mut first, mut later, mut got) = (0.0f64, 0.0f64, vec![0.0; n]);
        line.follow(start, &ways);
        for step in 1..seconds * 50 {
            let now = start + Duration::from_millis(step as u64 * 20);
            for i in 0..n {
                while busy[i] <= now {
                    busy[i] = now + line.reserve(now, 65536, Some(ip(i)), false);
                    full += 65536.0;
                    queue[i] += 65536.0;
                    got[i] += 65536.0 / seconds as f64;
                    if busy[i] == now {
                        busy[i] += Duration::from_millis(1);
                    }
                }
                queue[i] = (queue[i] - down[i] * 0.02).max(0.0);
            }
            full = (full - up * 0.02).max(0.0);
            for i in 0..n {
                let extra = full / up + queue[i] / down[i];
                ways[i].1 = Some(extra);
                let longest = if step < 250 { &mut first } else { &mut later };
                *longest = longest.max(extra);
            }
            line.follow(now, &ways);
        }
        (first, later, got)
    }

    #[test]
    fn a_home_line_is_not_filled_by_the_mods_and_not_left_idle() {
        for mbit in [5.0, 10.0, 20.0, 50.0] {
            let up = mbit * 125_000.0;
            let (first, later, got) = play(up, &[1.0e9; 4], 60);
            let all: f64 = got.iter().sum();
            println!(
                "{mbit} Mbit: {first:.2} s, {later:.2} s, {:.0} %",
                all / up * 100.0
            );
            assert!(later < 0.35, "{mbit} Mbit: {later}");
            assert!(all > 0.5 * up, "{mbit} Mbit: {all} of {up}");
        }
    }

    #[test]
    fn a_player_with_a_slow_line_slows_nobody_else() {
        let (_, _, got) = play(1.0e9, &[500_000.0, 1.0e9], 60);
        println!("{got:?}");
        assert!(got[0] < 600_000.0 && got[1] > 2.0e6, "{got:?}");
    }

    #[test]
    fn without_players_only_the_limit_counts_and_silence_changes_nothing() {
        let now = Instant::now();
        let mut line = Line::new(now, 8.0 * LEAST);
        let speed = |l: &Line| l.all.pacer.bytes_per_second;
        line.follow(now, &[]);
        assert_eq!(speed(&line), 8.0 * LEAST);
        let ip = IpAddr::from([10, 0, 0, 1]);
        for s in 0..20 {
            line.follow(now + Duration::from_secs(s), &[(ip, None)]);
            assert_eq!(speed(&line), LEAST);
        }
        line.follow(now + Duration::from_secs(21), &[]);
        assert_eq!(speed(&line), 8.0 * LEAST);
        // a line that is full of something else leaves the speed alone
        for s in 22..40 {
            line.follow(now + Duration::from_secs(s), &[(ip, Some(0.5))]);
            assert_eq!(speed(&line), LEAST);
            assert_eq!(line.all.filled_at, None);
        }
        line.follow(now + Duration::from_secs(41), &[]);
        // what can wait leaves half to what cannot
        assert_eq!(line.unhurried.bytes_per_second, 4.0 * LEAST);
    }
}
