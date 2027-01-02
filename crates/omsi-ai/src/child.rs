//! The programs that work beside the game: started when they are first needed, started again a
//! few times when they crash, and gone when the game is gone.

use crate::AiError;
use crate::http::Client;
use std::ffi::OsString;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use url::Url;

const START_LIMIT: Duration = Duration::from_secs(120);
const MAX_STARTS: usize = 3;
const STARTS_WITHIN: Duration = Duration::from_secs(600);
/// Settings of the player's system that would change what these programs do.
const FOREIGN: &[&str] = &["LLAMA_", "AUDIOCPP_", "OMSI_", "LD_PRELOAD"];

pub struct Program {
    pub path: PathBuf,
    pub args: Vec<OsString>,
    pub env: Vec<(&'static str, String)>,
    pub log: Option<PathBuf>,
}

/// A server that runs, with what speaks to it.
type Running<C> = Option<(Guarded, C)>;

pub struct Kept<C> {
    running: Mutex<Running<C>>,
    starts: Mutex<Vec<Instant>>,
    stopped: AtomicBool,
}

impl<C> Default for Kept<C> {
    fn default() -> Self {
        Kept {
            running: Mutex::new(None),
            starts: Mutex::new(Vec::new()),
            stopped: AtomicBool::new(false),
        }
    }
}

impl<C: Clone> Kept<C> {
    fn running(&self) -> MutexGuard<'_, Running<C>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What speaks to the server, which `start` starts when it does not run.
    pub fn client(
        &self,
        start: impl FnOnce() -> Result<(Guarded, C), AiError>,
    ) -> Result<C, AiError> {
        if self.stopped.load(Ordering::Relaxed) {
            return Err(AiError::Cancelled);
        }
        let mut running = self.running();
        if let Some((child, client)) = running.as_mut() {
            if child.is_alive() {
                return Ok(client.clone());
            }
            log::warn!("AI: the local engine has stopped by itself");
            *running = None;
        }
        self.may_start()?;
        let (child, client) = start()?;
        *running = Some((child, client.clone()));
        Ok(client)
    }

    fn may_start(&self) -> Result<(), AiError> {
        let mut starts = self.starts.lock().unwrap_or_else(PoisonError::into_inner);
        starts.retain(|t| t.elapsed() < STARTS_WITHIN);
        if starts.len() >= MAX_STARTS {
            return Err(AiError::Setup("the local AI engine keeps crashing".into()));
        }
        starts.push(Instant::now());
        Ok(())
    }

    /// Starts `program` and waits until it answers at `health`.
    pub fn start(&self, program: &Program, health: &Url) -> Result<Guarded, AiError> {
        let mut child = Guarded::spawn(program).map_err(failed)?;
        let health = Client::new(health.clone(), Vec::new());
        let since = Instant::now();
        while health.get("health", Duration::from_secs(2)).is_err() {
            if !child.is_alive() {
                return Err(AiError::Setup(
                    "the local AI engine ended while it loaded the model".into(),
                ));
            }
            if self.stopped.load(Ordering::Relaxed) {
                return Err(AiError::Cancelled);
            }
            if since.elapsed() > START_LIMIT {
                return Err(AiError::Timeout);
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        log::info!(
            "AI: the local engine is ready after {:.1} s",
            since.elapsed().as_secs_f32()
        );
        Ok(child)
    }

    pub fn pid(&self) -> Option<u32> {
        self.running().as_ref().map(|r| r.0.process.id())
    }

    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
        *self.running() = None;
    }
}

fn failed(e: std::io::Error) -> AiError {
    AiError::Setup(format!("the local AI engine did not start: {e}"))
}

/// A free port of this computer and the address of a server there.
pub fn free_address() -> Result<(u16, Url), AiError> {
    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .and_then(|l| l.local_addr())
        .map_err(failed)?
        .port();
    let url = Url::parse(&format!("http://127.0.0.1:{port}"));
    Ok((port, url.map_err(|e| AiError::Setup(e.to_string()))?))
}

/// A child that never outlives this program, however that ends.
pub struct Guarded {
    process: Child,
    #[cfg(windows)]
    _job: std::os::windows::io::OwnedHandle,
}

/// Waits on a pipe that closes when the game is gone, then ends the process it was started in.
#[cfg(unix)]
const WATCH: &str = r#"exec 3<&0; (read -r _ <&3 || kill -9 $$) & exec "$@" </dev/null 3<&-"#;

impl Guarded {
    pub fn spawn(program: &Program) -> std::io::Result<Guarded> {
        #[cfg(unix)]
        let mut command = {
            let mut c = Command::new("/bin/sh");
            c.args(["-c", WATCH, "openomsi-ai"]).arg(&program.path);
            c
        };
        #[cfg(not(unix))]
        let mut command = Command::new(&program.path);
        command.args(&program.args);
        for (name, _) in std::env::vars_os() {
            let name = name.to_string_lossy();
            if FOREIGN.iter().any(|f| name.starts_with(f)) {
                command.env_remove(&*name);
            }
        }
        command
            .envs(program.env.iter().map(|(name, value)| (name, value)))
            .current_dir(program.path.parent().unwrap_or(Path::new(".")))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(match program.log.as_ref().map(std::fs::File::create) {
                Some(Ok(file)) => file.into(),
                _ => Stdio::null(),
            });
        Self::run(command)
    }

    #[cfg(not(windows))]
    fn run(mut command: Command) -> std::io::Result<Guarded> {
        Ok(Guarded {
            process: command.spawn()?,
        })
    }

    #[cfg(windows)]
    fn run(mut command: Command) -> std::io::Result<Guarded> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use std::os::windows::process::CommandExt;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::JobObjects::*;
        use windows::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW};
        command.creation_flags(CREATE_NO_WINDOW.0 | BELOW_NORMAL_PRIORITY_CLASS.0);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: the job handle is owned from its creation on and `limits` outlives the call
        let job = unsafe {
            let job = OwnedHandle::from_raw_handle(CreateJobObjectW(None, None)?.0);
            SetInformationJobObject(
                HANDLE(job.as_raw_handle()),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            )?;
            job
        };
        let mut process = command.spawn()?;
        // SAFETY: both handles are open, the child's for as long as `process` lives
        let (group, child) = (HANDLE(job.as_raw_handle()), HANDLE(process.as_raw_handle()));
        if let Err(e) = unsafe { AssignProcessToJobObject(group, child) } {
            let _ = process.kill();
            return Err(e.into());
        }
        Ok(Guarded { process, _job: job })
    }

    pub fn is_alive(&mut self) -> bool {
        matches!(self.process.try_wait(), Ok(None))
    }
}

impl Drop for Guarded {
    fn drop(&mut self) {
        // (a line tells the watcher to go without killing: the number may belong to another by then)
        if let Some(mut pipe) = self.process.stdin.take() {
            let _ = std::io::Write::write_all(&mut pipe, b"done\n");
        }
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}
