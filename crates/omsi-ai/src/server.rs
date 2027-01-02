use crate::child::{self, Guarded, Kept, Program};
use crate::config::Config;
use crate::hardware::{self, GAME_VRAM};
use crate::provider::openai::OpenAi;
use crate::provider::{Provider, Reply, Request};
use crate::secret::Secret;
use crate::{
    AiError,
    catalogue::{self, Engine},
};
use ring::rand::{SecureRandom, SystemRandom};
use std::path::PathBuf;
use std::sync::Arc;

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
    let program = Engine::Words
        .program()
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

/// A llama.cpp server of our own: a separate process, started at the first question.
pub struct LocalServer {
    launch: Launch,
    kept: Kept<Arc<OpenAi>>,
}

impl LocalServer {
    pub fn new(launch: Launch) -> LocalServer {
        LocalServer {
            launch,
            kept: Kept::default(),
        }
    }

    fn start(&self) -> Result<(Guarded, Arc<OpenAi>), AiError> {
        let (port, mut address) = child::free_address()?;
        address.set_path("v1");
        let key = random_key()?;
        let mut args = vec!["-m".into(), self.launch.model.clone().into()];
        args.extend(arguments(&self.launch, port).into_iter().map(Into::into));
        let program = Program {
            path: self.launch.program.clone(),
            args,
            env: vec![("LLAMA_API_KEY", key.reveal().to_string())],
            log: self.launch.log.clone(),
        };
        let child = self.kept.start(&program, &address)?;
        let client = OpenAi::own_server(address, &self.name(), key);
        Ok((child, Arc::new(client)))
    }

    fn name(&self) -> String {
        let name = self.launch.model.file_stem().unwrap_or_default();
        name.to_string_lossy().into_owned()
    }

    /// The process number, for the tests and the page that shows what the AI uses.
    pub fn pid(&self) -> Option<u32> {
        self.kept.pid()
    }
}

impl Provider for LocalServer {
    fn complete(&self, request: &Request) -> Result<Reply, AiError> {
        self.kept.client(|| self.start())?.complete(request)
    }

    fn models(&self) -> Result<Vec<String>, AiError> {
        Ok(vec![self.name()])
    }

    fn stop(&self) {
        self.kept.stop();
    }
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
