//! Every log record of the process, kept in memory for the console and the log widget.
//!
//! The game's logger hands each record here as well as to `game.log` ([`record`]); the
//! console adds its own lines ([`push`]). The newest `CAPACITY` stay; each has a sequence
//! number, so a view remembers how far it has read. `log record <file>` writes the records
//! as they come to a file of their own.

use std::collections::VecDeque;
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;

pub const CAPACITY: usize = 20_000;

/// Where a line came from: the log, or the console itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Error,
    Warn,
    Info,
    Debug,
    Trace,
    /// A command typed into the console.
    Input,
    /// What a command answered.
    Output,
}

impl Level {
    pub fn of(l: log::Level) -> Level {
        match l {
            log::Level::Error => Level::Error,
            log::Level::Warn => Level::Warn,
            log::Level::Info => Level::Info,
            log::Level::Debug => Level::Debug,
            log::Level::Trace => Level::Trace,
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            Level::Error => "E",
            Level::Warn => "W",
            Level::Info => "I",
            Level::Debug => "D",
            Level::Trace => "T",
            Level::Input => ">",
            Level::Output => " ",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub seq: u64,
    /// Seconds since the process started logging.
    pub t: f64,
    pub level: Level,
    pub target: String,
    pub text: String,
}

struct Bus {
    entries: VecDeque<Entry>,
    next: u64,
    start: Option<Instant>,
    file: Option<std::io::BufWriter<std::fs::File>>,
}

static BUS: Mutex<Bus> = Mutex::new(Bus {
    entries: VecDeque::new(),
    next: 0,
    start: None,
    file: None,
});

fn bus() -> std::sync::MutexGuard<'static, Bus> {
    BUS.lock().unwrap_or_else(|e| e.into_inner())
}

/// A line of the console or the log.
pub fn push(level: Level, target: &str, text: &str) {
    let mut b = bus();
    let t = b
        .start
        .get_or_insert_with(Instant::now)
        .elapsed()
        .as_secs_f64();
    let seq = b.next;
    b.next += 1;
    if let Some(f) = b.file.as_mut() {
        let _ = writeln!(f, "{t:10.3} {} {target}: {text}", level.tag());
    }
    if b.entries.len() >= CAPACITY {
        b.entries.pop_front();
    }
    b.entries.push_back(Entry {
        seq,
        t,
        level,
        target: target.to_string(),
        text: text.to_string(),
    });
}

/// A record of the `log` crate (the game's logger calls this for every one it writes).
pub fn record(r: &log::Record) {
    // (the tools' own `log::` calls come back here too: that is wanted)
    push(Level::of(r.level()), r.target(), &r.args().to_string());
}

/// The sequence number the next line will get.
pub fn next_seq() -> u64 {
    bus().next
}

/// The oldest line still kept.
pub fn first_seq() -> u64 {
    let b = bus();
    b.entries.front().map_or(b.next, |e| e.seq)
}

/// The lines from `seq` on (those still kept), each given to `f`.
pub fn since(seq: u64, mut f: impl FnMut(&Entry)) {
    let b = bus();
    let first = b.entries.front().map_or(b.next, |e| e.seq);
    let skip = seq.saturating_sub(first) as usize;
    for e in b.entries.iter().skip(skip) {
        f(e);
    }
}

/// The lines with these sequence numbers (those still kept), in order.
pub fn get_many(seqs: &[u64]) -> Vec<Entry> {
    let b = bus();
    let first = b.entries.front().map_or(b.next, |e| e.seq);
    seqs.iter()
        .filter_map(|s| s.checked_sub(first))
        .filter_map(|i| b.entries.get(i as usize).cloned())
        .collect()
}

pub fn clear() {
    bus().entries.clear();
}

/// The kept lines into a file.
pub fn save(path: &Path) -> std::io::Result<usize> {
    let b = bus();
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    for e in &b.entries {
        writeln!(f, "{:10.3} {} {}: {}", e.t, e.level.tag(), e.target, e.text)?;
    }
    f.flush()?;
    Ok(b.entries.len())
}

/// New lines also go to `path` from now on (None: no longer).
pub fn record_to(path: Option<&Path>) -> std::io::Result<()> {
    let file = match path {
        Some(p) => {
            if let Some(d) = p.parent() {
                std::fs::create_dir_all(d)?;
            }
            Some(std::io::BufWriter::new(std::fs::File::create(p)?))
        }
        None => None,
    };
    let mut b = bus();
    if let Some(mut old) = b.file.take() {
        let _ = old.flush();
    }
    b.file = file;
    Ok(())
}

pub fn recording() -> bool {
    bus().file.is_some()
}

/// The recording's file written out (once a second is enough).
pub fn flush() {
    if let Some(f) = bus().file.as_mut() {
        let _ = f.flush();
    }
}

/// How many lines of each of error, warning there are among the kept ones.
pub fn problems() -> (usize, usize) {
    let b = bus();
    b.entries.iter().fold((0, 0), |(e, w), x| match x.level {
        Level::Error => (e + 1, w),
        Level::Warn => (e, w + 1),
        _ => (e, w),
    })
}

/// What a log view shows: levels, a text in the target or the line, and the lines it
/// matched so far (kept as it goes: only new lines are looked at).
#[derive(Default)]
pub struct View {
    pub query: String,
    /// Levels shown: error, warn, info, debug, trace, console.
    pub levels: [bool; 6],
    matched: Vec<u64>,
    scanned: u64,
    seen_query: String,
    seen_levels: [bool; 6],
}

impl View {
    pub fn new() -> View {
        View {
            levels: [true, true, true, false, false, true],
            ..Default::default()
        }
    }

    fn shows(&self, e: &Entry, q: &str) -> bool {
        let k = match e.level {
            Level::Error => 0,
            Level::Warn => 1,
            Level::Info => 2,
            Level::Debug => 3,
            Level::Trace => 4,
            Level::Input | Level::Output => 5,
        };
        self.levels[k]
            && (q.is_empty()
                || e.text.to_ascii_lowercase().contains(q)
                || e.target.to_ascii_lowercase().contains(q))
    }

    /// Bring the matches up to date; their count.
    pub fn update(&mut self) -> usize {
        if self.query != self.seen_query || self.levels != self.seen_levels {
            self.matched.clear();
            self.scanned = 0;
            self.seen_query = self.query.clone();
            self.seen_levels = self.levels;
        }
        let q = self.query.to_ascii_lowercase();
        let first = first_seq();
        self.matched.retain(|s| *s >= first);
        let mut add = Vec::new();
        let from = self.scanned.max(first);
        since(from, |e| {
            if self.shows(e, &q) {
                add.push(e.seq);
            }
        });
        self.matched.extend(add);
        self.scanned = next_seq();
        self.matched.len()
    }

    /// Lines `from..to` of the matches.
    pub fn rows(&self, from: usize, to: usize) -> Vec<Entry> {
        let to = to.min(self.matched.len());
        get_many(&self.matched[from.min(to)..to])
    }

    pub fn len(&self) -> usize {
        self.matched.len()
    }

    pub fn is_empty(&self) -> bool {
        self.matched.is_empty()
    }
}

static CAPTURE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(3);

/// The most detailed level the console keeps (`log.capture`): error, warn, info, debug,
/// trace.
pub fn set_capture(level: &str) {
    let n = match level {
        "error" => 1,
        "warn" => 2,
        "debug" => 4,
        "trace" => 5,
        _ => 3,
    };
    let was = CAPTURE.swap(n, std::sync::atomic::Ordering::Relaxed);
    if was != n {
        // (the `log` crate passes nothing more detailed than its max level to the logger)
        let base = BASE.load(std::sync::atomic::Ordering::Relaxed);
        log::set_max_level(level_filter(base.max(n)));
    }
}

/// The level the game's logger writes to its own file (the `log` crate's max level is kept
/// at the more detailed of this and [`capture`]).
static BASE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(3);

pub fn set_base_level(l: log::LevelFilter) {
    BASE.store(l as usize, std::sync::atomic::Ordering::Relaxed);
    let n = CAPTURE.load(std::sync::atomic::Ordering::Relaxed);
    log::set_max_level(level_filter((l as usize).max(n)));
}

fn level_filter(n: usize) -> log::LevelFilter {
    match n {
        0 => log::LevelFilter::Off,
        1 => log::LevelFilter::Error,
        2 => log::LevelFilter::Warn,
        3 => log::LevelFilter::Info,
        4 => log::LevelFilter::Debug,
        _ => log::LevelFilter::Trace,
    }
}

/// The level the console keeps, for the game's logger (which passes records at least this
/// detailed to [`record`] even where `game.log` leaves them out).
pub fn capture() -> log::LevelFilter {
    level_filter(CAPTURE.load(std::sync::atomic::Ordering::Relaxed))
}
