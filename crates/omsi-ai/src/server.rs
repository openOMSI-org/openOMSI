use crate::config::Config;
use crate::hardware::{self, GAME_VRAM};
use crate::provider::openai::OpenAi;
use crate::provider::{Provider, Reply, Request};
use crate::secret::Secret;
use crate::{AiError, catalogue};
use ring::rand::{SecureRandom, SystemRandom};
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use url::Url;

const START_LIMIT: Duration = Duration::from_secs(120);
const MAX_STARTS: usize = 3;
const STARTS_WITHIN: Duration = Duration::from_secs(600);
const CONTEXT: u32 = 3072;

/// How `llama-server` is started.
#[derive(Clone, Debug)]
pub struct Launch {
    pub program: PathBuf,
    pub model: PathBuf,
    pub threads: u32,
    pub gpu: bool,
    pub slots: u32,
    pub log: Option<PathBuf>,
}

pub fn provider(config: &Config, model: &str, slots: u32) -> Result<Arc<dyn Provider>, AiError> {
    let program = catalogue::engine_program()
        .ok_or_else(|| AiError::Setup("the local AI engine is not installed".into()))?;
    let model = catalogue::model_path(model)
        .filter(|p| p.is_file())
        .ok_or_else(|| AiError::Setup("the chosen model is not downloaded".into()))?;
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get() as u32);
    Ok(Arc::new(LocalServer::new(Launch {
        program,
        model,
        threads: hardware::threads(config.local.threads, cores),
        gpu: config.local.gpu,
        slots: slots.max(1),
        log: catalogue::folder().map(|f| f.join("server.log")),
    })))
}

struct Running {
    child: Guarded,
    client: Arc<OpenAi>,
}

/// A llama.cpp server of our own: a separate process, started at the first question, started
/// again a few times when it crashes, and ended with the game.
pub struct LocalServer {
    launch: Launch,
    running: Mutex<Option<Running>>,
    starts: Mutex<Vec<Instant>>,
    stopped: AtomicBool,
}

impl LocalServer {
    pub fn new(launch: Launch) -> LocalServer {
        LocalServer {
            launch,
            running: Mutex::new(None),
            starts: Mutex::new(Vec::new()),
            stopped: AtomicBool::new(false),
        }
    }

    fn client(&self) -> Result<Arc<OpenAi>, AiError> {
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(now) = running.as_mut() {
            if now.child.is_alive() {
                return Ok(now.client.clone());
            }
            log::warn!("AI: the local engine has stopped by itself");
            *running = None;
        }
        self.may_start()?;
        let started = self.start()?;
        let client = started.client.clone();
        *running = Some(started);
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

    fn start(&self) -> Result<Running, AiError> {
        let failed =
            |e: std::io::Error| AiError::Setup(format!("the local AI engine did not start: {e}"));
        let port = free_port().map_err(failed)?;
        let key = random_key()?;
        let mut child = Guarded::spawn(&self.launch, port, &key).map_err(failed)?;
        let address = Url::parse(&format!("http://127.0.0.1:{port}/v1"))
            .map_err(|e| AiError::Setup(e.to_string()))?;
        let health = crate::http::Client::new(address.clone(), Vec::new());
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
        let name = self.launch.model.file_stem().unwrap_or_default();
        Ok(Running {
            child,
            client: Arc::new(OpenAi::own_server(address, &name.to_string_lossy(), key)),
        })
    }

    /// The process number, for the tests and the page that shows what the AI uses.
    pub fn pid(&self) -> Option<u32> {
        let running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        running.as_ref().map(|r| r.child.process.id())
    }
}

impl Provider for LocalServer {
    fn complete(&self, request: &Request) -> Result<Reply, AiError> {
        if self.stopped.load(Ordering::Relaxed) {
            return Err(AiError::Cancelled);
        }
        self.client()?.complete(request)
    }

    fn models(&self) -> Result<Vec<String>, AiError> {
        Ok(vec![
            self.launch
                .model
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        ])
    }

    fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
        *self.running.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

fn free_port() -> std::io::Result<u16> {
    Ok(TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?
        .local_addr()?
        .port())
}

fn random_key() -> Result<Secret, AiError> {
    let mut bytes = [0u8; 24];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| AiError::Setup("the system gave no random numbers".into()))?;
    Secret::new(&bytes.iter().map(|b| format!("{b:02x}")).collect::<String>())
}

fn arguments(launch: &Launch, port: u16) -> Vec<String> {
    let slots = launch.slots.to_string();
    let context = (CONTEXT * launch.slots).to_string();
    let threads = launch.threads.to_string();
    let margin = (GAME_VRAM / (1024 * 1024)).to_string();
    let mut list: Vec<String> = [
        "--host",
        "127.0.0.1",
        "--port",
        &port.to_string(),
        "-np",
        &slots,
        "-c",
        &context,
        "-t",
        &threads,
        "-tb",
        &threads,
        "--threads-http",
        "2",
        "--prio",
        "-1",
        "--cache-ram",
        "0",
        "--offline",
        "--no-ui",
        "--no-slots",
        "--reasoning",
        "off",
        "--log-verbosity",
        "2",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let place: &[&str] = if launch.gpu {
        &["--fit", "on", "--fit-target", &margin]
    } else {
        &["--device", "none", "-ngl", "0"]
    };
    list.extend(place.iter().map(|s| s.to_string()));
    list
}

/// A child that never outlives this program, however that ends.
struct Guarded {
    process: Child,
    #[cfg(windows)]
    _job: std::os::windows::io::OwnedHandle,
}

/// Waits on a pipe that closes when the game is gone, then ends the process it was started in.
#[cfg(unix)]
const WATCH: &str = r#"exec 3<&0; (read -r _ <&3 || kill -9 $$) & exec "$@" </dev/null 3<&-"#;

impl Guarded {
    fn spawn(launch: &Launch, port: u16, key: &Secret) -> std::io::Result<Guarded> {
        #[cfg(unix)]
        let mut command = {
            let mut c = Command::new("/bin/sh");
            c.args(["-c", WATCH, "openomsi-ai"]).arg(&launch.program);
            c
        };
        #[cfg(not(unix))]
        let mut command = Command::new(&launch.program);
        command.arg("-m").arg(&launch.model);
        command.args(arguments(launch, port));
        for (name, _) in std::env::vars_os() {
            let name = name.to_string_lossy();
            if name.starts_with("LLAMA_") || name.starts_with("OMSI_") || name == "LD_PRELOAD" {
                command.env_remove(&*name);
            }
        }
        command
            .env("LLAMA_API_KEY", key.reveal())
            .current_dir(launch.program.parent().unwrap_or(Path::new(".")))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(match launch.log.as_ref().map(std::fs::File::create) {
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

    fn is_alive(&mut self) -> bool {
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
