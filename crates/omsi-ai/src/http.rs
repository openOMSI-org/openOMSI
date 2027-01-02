use crate::AiError;
use serde_json::Value;
use std::io::Read;
use std::time::{Duration, Instant};
use url::{Host, Url};

const MAX_BODY: u64 = 1024 * 1024;
/// Half a minute of speech as a WAV file is far below this.
const MAX_SOUND: u64 = 16 * 1024 * 1024;
const BOUNDARY: &str = "openOMSI-5d41c0a77e9b4f2f8c3a";

/// The address of a service, checked: HTTPS, or plain HTTP inside the own computer or network.
pub fn address(text: &str) -> Result<Url, AiError> {
    let bad = |why: &str| AiError::Setup(format!("the address {why}"));
    let url = Url::parse(text.trim()).map_err(|_| bad("is not valid"))?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(bad("must not contain a name or password"));
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(bad("must end before any ? or #"));
    }
    match url.scheme() {
        "https" if url.host().is_some() => Ok(url),
        "http" if is_near(&url) => Ok(url),
        "http" => Err(bad("must start with https:// outside your own network")),
        _ => Err(bad("must start with https://")),
    }
}

pub fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain(name)) => name == "localhost",
        None => false,
    }
}

fn is_near(url: &Url) -> bool {
    let private = match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_private(),
        Some(Host::Ipv6(ip)) => ip.is_unique_local(),
        _ => false,
    };
    private || is_loopback(url)
}

/// `path` below the address `base`.
pub fn join(base: &Url, path: &str) -> String {
    format!("{}/{path}", base.as_str().trim_end_matches('/'))
}

fn agent(url: &Url) -> ureq::Agent {
    connected(url, builder().redirects(0))
}

/// For large files: servers send them on to another address, which must be HTTPS as well.
pub(crate) fn download_agent(url: &Url) -> ureq::Agent {
    let builder = builder()
        .timeout_read(Duration::from_secs(30))
        .redirects(5)
        .https_only(url.scheme() == "https");
    connected(url, builder)
}

fn builder() -> ureq::AgentBuilder {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .user_agent(concat!("openOMSI/", env!("CARGO_PKG_VERSION")))
}

fn connected(url: &Url, builder: ureq::AgentBuilder) -> ureq::Agent {
    let proxy = if is_near(url) {
        None
    } else {
        omsi_platform::proxy::system_proxy().and_then(|p| ureq::Proxy::new(&p).ok())
    };
    match proxy {
        Some(proxy) => builder.proxy(proxy).build(),
        None => builder.try_proxy_from_env(false).build(),
    }
}

/// One service: its address and the headers that say who asks.
pub struct Client {
    base: Url,
    agent: ureq::Agent,
    headers: Vec<(&'static str, String)>,
}

impl Client {
    pub fn new(base: Url, headers: Vec<(&'static str, String)>) -> Client {
        Client {
            agent: agent(&base),
            base,
            headers,
        }
    }

    pub fn post(&self, path: &str, body: &Value, timeout: Duration) -> Result<Value, AiError> {
        let sent = self.send(path, body, timeout);
        self.read(sent, Instant::now() + timeout)
    }

    fn send(
        &self,
        path: &str,
        body: &Value,
        timeout: Duration,
    ) -> Result<ureq::Response, ureq::Error> {
        let request = self.request("POST", path, timeout);
        (request.set("content-type", "application/json")).send_bytes(body.to_string().as_bytes())
    }

    /// Like [`Client::post`], for an answer that is a sound.
    pub fn post_for_sound(
        &self,
        path: &str,
        body: &Value,
        timeout: Duration,
    ) -> Result<Vec<u8>, AiError> {
        let sent = self.send(path, body, timeout);
        let until = Instant::now() + timeout;
        bytes(self.accepted(sent, until)?, until, MAX_SOUND)
    }

    /// Sends a WAV file with some fields, as a form does.
    pub fn upload(
        &self,
        path: &str,
        fields: &[(&str, &str)],
        wav: &[u8],
        timeout: Duration,
    ) -> Result<Value, AiError> {
        let mut form = Vec::with_capacity(wav.len() + 1024);
        for (name, value) in fields {
            let part = format!(
                "--{BOUNDARY}\r\ncontent-disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            );
            form.extend_from_slice(part.as_bytes());
        }
        let head = format!(
            "--{BOUNDARY}\r\ncontent-disposition: form-data; name=\"file\"; \
             filename=\"speech.wav\"\r\ncontent-type: audio/wav\r\n\r\n"
        );
        form.extend_from_slice(head.as_bytes());
        form.extend_from_slice(wav);
        form.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
        let kind = format!("multipart/form-data; boundary={BOUNDARY}");
        let request = self.request("POST", path, timeout);
        let sent = request.set("content-type", &kind).send_bytes(&form);
        self.read(sent, Instant::now() + timeout)
    }

    pub fn get(&self, path: &str, timeout: Duration) -> Result<Value, AiError> {
        let sent = self.request("GET", path, timeout).call();
        self.read(sent, Instant::now() + timeout)
    }

    fn request(&self, method: &str, path: &str, timeout: Duration) -> ureq::Request {
        let request = self
            .agent
            .request(method, &join(&self.base, path))
            .timeout(timeout);
        self.headers
            .iter()
            .fold(request, |r, (name, value)| r.set(name, value))
    }

    fn read(
        &self,
        sent: Result<ureq::Response, ureq::Error>,
        until: Instant,
    ) -> Result<Value, AiError> {
        body(self.accepted(sent, until)?, until)
    }

    fn accepted(
        &self,
        sent: Result<ureq::Response, ureq::Error>,
        until: Instant,
    ) -> Result<ureq::Response, AiError> {
        match sent {
            Ok(response) if response.status() < 300 => Ok(response),
            Ok(response) => Err(AiError::Rejected(
                response.status(),
                "it points to another address".into(),
            )),
            Err(ureq::Error::Status(status, response)) => {
                Err(self.refusal(status, response, until))
            }
            Err(ureq::Error::Transport(e)) => Err(transport(&e)),
        }
    }

    fn refusal(&self, status: u16, response: ureq::Response, until: Instant) -> AiError {
        let wait = response
            .header("retry-after")
            .and_then(|s| s.trim().parse().ok())
            .map(Duration::from_secs);
        match status {
            401 | 403 => AiError::Auth,
            404 => AiError::NotFound,
            429 => AiError::RateLimited(wait),
            500.. => AiError::Server(status),
            _ => {
                let answer = body(response, until).unwrap_or_default();
                let why = answer["error"]["message"]
                    .as_str()
                    .or_else(|| answer["error"].as_str())
                    .unwrap_or_default();
                AiError::Rejected(status, self.without_secrets(why))
            }
        }
    }

    fn without_secrets(&self, text: &str) -> String {
        let text = self.headers.iter().fold(text.to_string(), |t, (_, value)| {
            let bare = value.strip_prefix("Bearer ").unwrap_or(value);
            if bare.len() < 8 {
                t
            } else {
                t.replace(bare, "(key)")
            }
        });
        crate::text::quoted(&text, 200)
    }
}

pub(crate) fn failure(e: &ureq::Error) -> AiError {
    match e {
        ureq::Error::Status(401 | 403, _) => AiError::Auth,
        ureq::Error::Status(404, _) => AiError::NotFound,
        ureq::Error::Status(status, _) => AiError::Server(*status),
        ureq::Error::Transport(e) => transport(e),
    }
}

fn transport(e: &ureq::Transport) -> AiError {
    let timed_out = std::error::Error::source(e)
        .and_then(|s| s.downcast_ref::<std::io::Error>())
        .is_some_and(is_timeout);
    if timed_out {
        AiError::Timeout
    } else {
        AiError::Unreachable
    }
}

fn is_timeout(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
    )
}

fn body(response: ureq::Response, until: Instant) -> Result<Value, AiError> {
    let bytes = bytes(response, until, MAX_BODY)?;
    serde_json::from_slice(&bytes).map_err(|_| AiError::Invalid("the service sent no JSON".into()))
}

fn bytes(response: ureq::Response, until: Instant, most: u64) -> Result<Vec<u8>, AiError> {
    let mut reader = response.into_reader().take(most + 1);
    let mut bytes = Vec::new();
    let mut piece = [0; 16 * 1024];
    loop {
        match reader.read(&mut piece) {
            Ok(0) => break,
            Ok(n) => bytes.extend_from_slice(&piece[..n]),
            Err(e) if is_timeout(&e) => return Err(AiError::Timeout),
            Err(_) => return Err(AiError::Unreachable),
        }
        if Instant::now() > until {
            return Err(AiError::Timeout);
        }
    }
    if bytes.len() as u64 > most {
        return Err(AiError::TooLarge);
    }
    Ok(bytes)
}
