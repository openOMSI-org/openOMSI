use crate::{AiError, http};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

const TRIES: u32 = 6;
const SPARE_DISK: u64 = 512 * 1024 * 1024;

/// A file to fetch, with the size and hash it must have.
#[derive(Clone, Debug)]
pub struct Item {
    pub url: String,
    pub size: u64,
    pub sha256: String,
    pub to: PathBuf,
}

impl Item {
    fn part(&self) -> PathBuf {
        let mut name = self.to.clone().into_os_string();
        name.push(".part");
        name.into()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Absent,
    Running,
    Checking,
    Paused,
    Failed,
    Done,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub state: State,
    pub bytes: u64,
    pub total: u64,
    pub error: Option<String>,
}

struct Job {
    bytes: AtomicU64,
    halt: AtomicBool,
    discard: AtomicBool,
    state: Mutex<(State, Option<String>)>,
}

impl Job {
    fn set(&self, state: State, error: Option<String>) {
        *locked(&self.state) = (state, error);
    }

    fn is_busy(&self) -> bool {
        matches!(locked(&self.state).0, State::Running | State::Checking)
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

type Finish = fn(&Path) -> Result<(), AiError>;

/// The downloads of this program, by name. Each runs only because the player asked for it.
#[derive(Default)]
pub struct Downloads(Mutex<HashMap<String, Arc<Job>>>);

impl Downloads {
    pub fn shared() -> &'static Downloads {
        static ALL: OnceLock<Downloads> = OnceLock::new();
        ALL.get_or_init(Downloads::default)
    }

    /// Starts or resumes `item`; `finish` runs on the checked file.
    pub fn start(&self, id: &str, item: Item, finish: Option<Finish>) -> Result<(), AiError> {
        http::address(&item.url)?;
        let mut jobs = locked(&self.0);
        if jobs.get(id).is_some_and(|j| j.is_busy()) {
            return Ok(());
        }
        let had = part_size(&item);
        room(&item, had)?;
        let job = Arc::new(Job {
            bytes: AtomicU64::new(had),
            halt: AtomicBool::new(false),
            discard: AtomicBool::new(false),
            state: Mutex::new((State::Running, None)),
        });
        jobs.insert(id.to_string(), job.clone());
        let name = id.to_string();
        let spawned = std::thread::Builder::new()
            .name("ai-download".into())
            .spawn(move || run(&name, &item, &job, finish));
        if let Err(e) = spawned {
            jobs.remove(id);
            return Err(AiError::Setup(e.to_string()));
        }
        Ok(())
    }

    pub fn pause(&self, id: &str) {
        if let Some(job) = locked(&self.0).get(id) {
            job.halt.store(true, Ordering::Relaxed);
        }
    }

    /// Stops the download and removes what it has fetched, or the finished file.
    pub fn remove(&self, id: &str, item: &Item) -> Result<(), AiError> {
        let mut jobs = locked(&self.0);
        if let Some(job) = jobs.get(id)
            && job.is_busy()
        {
            job.discard.store(true, Ordering::Relaxed);
            job.halt.store(true, Ordering::Relaxed);
            return Ok(());
        }
        jobs.remove(id);
        for path in [item.part(), item.to.clone()] {
            match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    return Err(AiError::Setup(format!(
                        "the file could not be removed: {e}"
                    )));
                }
                _ => {}
            }
        }
        Ok(())
    }

    pub fn progress(&self, id: &str, item: &Item, installed: bool) -> Progress {
        let job = locked(&self.0).get(id).cloned();
        let (state, error) = match &job {
            Some(job) => locked(&job.state).clone(),
            None => (State::Absent, None),
        };
        let had = part_size(item);
        let (state, bytes) = match state {
            State::Running | State::Checking => {
                (state, job.map_or(0, |j| j.bytes.load(Ordering::Relaxed)))
            }
            State::Failed => (State::Failed, had),
            _ if installed => (State::Done, item.size),
            _ if had > 0 => (State::Paused, had),
            _ => (State::Absent, 0),
        };
        Progress {
            state,
            bytes,
            total: item.size,
            error: error.filter(|_| state == State::Failed),
        }
    }
}

fn part_size(item: &Item) -> u64 {
    std::fs::metadata(item.part()).map_or(0, |m| m.len())
}

fn room(item: &Item, had: u64) -> Result<(), AiError> {
    let needed = item.size.saturating_sub(had) + SPARE_DISK;
    match omsi_cfg::disk_space::free_space(&item.to) {
        Some(free) if free < needed => {
            Err(AiError::Setup("there is not enough free disk space".into()))
        }
        _ => Ok(()),
    }
}

fn run(id: &str, item: &Item, job: &Job, finish: Option<Finish>) {
    let result = fetch(item, job).and_then(|done| {
        if !done {
            return Ok(false);
        }
        job.set(State::Checking, None);
        verify(item)?;
        std::fs::rename(item.part(), &item.to).map_err(disk)?;
        finish.map_or(Ok(()), |f| f(&item.to)).map(|()| true)
    });
    if job.discard.load(Ordering::Relaxed) {
        let _ = std::fs::remove_file(item.part());
        let _ = std::fs::remove_file(&item.to);
        job.set(State::Absent, None);
        return;
    }
    match result {
        Ok(true) => {
            log::info!("AI: {id} is downloaded");
            job.set(State::Done, None);
        }
        Ok(false) => job.set(State::Paused, None),
        Err(e) => {
            log::warn!("AI: {id} could not be downloaded: {e}");
            job.set(State::Failed, Some(e.to_string()));
        }
    }
}

fn disk(e: std::io::Error) -> AiError {
    AiError::Setup(format!("the file could not be written: {e}"))
}

/// Fetches the rest of `item`, again after a dropped line; `false` when it was halted.
fn fetch(item: &Item, job: &Job) -> Result<bool, AiError> {
    if let Some(dir) = item.to.parent() {
        std::fs::create_dir_all(dir).map_err(disk)?;
    }
    let mut out = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(item.part())
        .map_err(disk)?;
    let agent = http::download_agent(&http::address(&item.url)?);
    let mut failures = 0;
    loop {
        let before = job.bytes.load(Ordering::Relaxed);
        match piece(&agent, item, job, &mut out) {
            Ok(done) => return Ok(done),
            Err(e) => {
                let moved = job.bytes.load(Ordering::Relaxed) > before;
                failures = if moved { 1 } else { failures + 1 };
                let lasting = matches!(e, AiError::Setup(_) | AiError::NotFound | AiError::Auth);
                if lasting || failures >= TRIES {
                    return Err(e);
                }
            }
        }
        for _ in 0..failures * 10 {
            if job.halt.load(Ordering::Relaxed) {
                return Ok(false);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

fn piece(agent: &ureq::Agent, item: &Item, job: &Job, out: &mut File) -> Result<bool, AiError> {
    let mut at = out.metadata().map_err(disk)?.len();
    if at > item.size {
        out.set_len(0).map_err(disk)?;
        at = 0;
    }
    if at == item.size {
        return Ok(true);
    }
    let mut request = agent.get(&item.url);
    if at > 0 {
        request = request.set("range", &format!("bytes={at}-"));
    }
    let response = request.call().map_err(|e| http::failure(&e))?;
    let resumed = response.status() == 206
        && response
            .header("content-range")
            .is_some_and(|r| r.starts_with(&format!("bytes {at}-")));
    if !resumed {
        out.set_len(0).map_err(disk)?;
        at = 0;
    }
    out.seek(SeekFrom::Start(at)).map_err(disk)?;
    job.bytes.store(at, Ordering::Relaxed);
    let mut from = response.into_reader();
    let mut buffer = vec![0; 128 * 1024];
    while at < item.size {
        if job.halt.load(Ordering::Relaxed) {
            return Ok(false);
        }
        let n = from.read(&mut buffer).map_err(|_| AiError::Unreachable)?;
        if n == 0 {
            return Err(AiError::Unreachable);
        }
        let n = n.min((item.size - at) as usize);
        out.write_all(&buffer[..n]).map_err(disk)?;
        at += n as u64;
        job.bytes.store(at, Ordering::Relaxed);
    }
    out.sync_all().map_err(disk)?;
    Ok(true)
}

fn verify(item: &Item) -> Result<(), AiError> {
    let mut file = File::open(item.part()).map_err(disk)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1024 * 1024];
    loop {
        let n = file.read(&mut buffer).map_err(disk)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    let found: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if found == item.sha256 {
        return Ok(());
    }
    drop(file);
    let _ = std::fs::remove_file(item.part());
    Err(AiError::Setup(
        "the downloaded file is not the expected one and was removed".into(),
    ))
}
