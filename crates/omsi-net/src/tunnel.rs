//! A free Cloudflare quick tunnel in front of the WebSocket gateway (`ws`): `cloudflared
//! tunnel --url http://127.0.0.1:<port>` gives an `https://<words>.trycloudflare.com` address
//! that reaches this machine from anywhere, through any router - no account, no port
//! forwarding, no VPN. The session code still says where the host is on the LAN and the
//! internet; the tunnel is the way in when neither answers.
//!
//! `cloudflared` is looked for next to the game, in `OMSI_CLOUDFLARED`, on the `PATH`, in
//! Homebrew's folders and in the game's own data folder; when it is nowhere, the game fetches
//! Cloudflare's own release build into its data folder the first time it hosts
//! (`ensure_cloudflared`) - the player installs nothing.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Where `cloudflared` is, if anywhere.
pub fn find_cloudflared() -> Option<PathBuf> {
    let exe = if cfg!(windows) {
        "cloudflared.exe"
    } else {
        "cloudflared"
    };
    if let Some(p) = omsi_cfg::flags::OMSI_CLOUDFLARED
        .live_os()
        .map(PathBuf::from)
        .filter(|p| p.is_file())
    {
        return Some(p);
    }
    // (`OMSI_CLOUDFLARED_OWN=1`: only the game's own copy, for testing the download)
    let own = own_dir()
        .filter(|d| d.join(VERIFIED).is_file())
        .map(|d| d.join(exe))
        .filter(|p| p.is_file());
    if omsi_cfg::flags::OMSI_CLOUDFLARED_OWN.live_os().is_some() {
        return own;
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(d) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.to_path_buf()))
    {
        dirs.push(d.clone());
        dirs.push(d.join("tools"));
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    dirs.extend(
        ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"]
            .iter()
            .map(PathBuf::from),
    );
    dirs.into_iter()
        .map(|d| d.join(exe))
        .find(|p| p.is_file())
        .or(own)
}

/// The game's own folder for the tools it fetches (`~/.openomsi/bin`).
fn own_dir() -> Option<PathBuf> {
    Some(omsi_cfg::folders::user_dir()?.join("bin"))
}

/// The cloudflared release the game fetches: a fixed version whose files' SHA-256 (as
/// GitHub lists them for the release) are checked before anything is run.
const RELEASE: &str = "2026.9.3";

/// Cloudflare's release file of cloudflared for this machine (a `.tgz` on macOS) and its
/// SHA-256.
fn release_asset() -> Option<(&'static str, &'static str)> {
    Some(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => (
            "cloudflared-darwin-arm64.tgz",
            "587c2cfb1c230fe36c7fa7727da78be459dae028cabe8c001291999350f07095",
        ),
        ("macos", "x86_64") => (
            "cloudflared-darwin-amd64.tgz",
            "d1155d0837487f261183b15c1eab6c4ebcad9dc49b94675f1524c3564cea3977",
        ),
        ("linux", "x86_64") => (
            "cloudflared-linux-amd64",
            "77e26d8d900e0b8469f416239d14b5f296525fdf79fee6f511ef55609e3fbac2",
        ),
        ("linux", "aarch64") => (
            "cloudflared-linux-arm64",
            "aaeb2d7d0da3614634c7e03ab13487a1522c2e79165ed2929cfe23d5e95b326d",
        ),
        ("linux", "arm") => (
            "cloudflared-linux-arm",
            "967dc371a3fedbf09e881c13ee7ba317155ebc336cbd4afb756b46fc6785e5af",
        ),
        // (Windows on ARM runs the x64 build)
        ("windows", "x86_64") | ("windows", "aarch64") => (
            "cloudflared-windows-amd64.exe",
            "f096265ec2fcbe9bb6e2d64268db167ced3fcbb83d894bdb9e2fcdb26f2ea7e2",
        ),
        ("windows", "x86") => (
            "cloudflared-windows-386.exe",
            "9b95ddc2eba67b86ed3dc4cc2a15881960563031b52ce564376af41fb91ad402",
        ),
        _ => return None,
    })
}

/// The marker written beside the game's own copy once its download was checked (a copy
/// without it - fetched by an older game unchecked - is fetched again).
const VERIFIED: &str = "cloudflared.verified";

/// cloudflared, fetched from Cloudflare's releases into the game's data folder when it is
/// not installed (once; later runs find it there). Blocks while it downloads (~20-40 MB):
/// call it off the game's main thread.
pub fn ensure_cloudflared() -> Option<PathBuf> {
    if let Some(p) = find_cloudflared() {
        return Some(p);
    }
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK.lock().ok()?;
    if let Some(p) = find_cloudflared() {
        return Some(p);
    }
    // (a failed download is not repeated for a while: the tunnel is retried more often than
    // that, and each try would fetch tens of megabytes again)
    static FAILED: Mutex<Option<Instant>> = Mutex::new(None);
    if FAILED
        .lock()
        .ok()?
        .is_some_and(|t| t.elapsed() < Duration::from_secs(30 * 60))
    {
        return None;
    }
    let fetched = fetch_cloudflared();
    if fetched.is_none() {
        *FAILED.lock().ok()? = Some(Instant::now());
    }
    fetched
}

/// Cloudflare's release build of cloudflared, downloaded, checked and installed into the
/// game's data folder (`ensure_cloudflared`).
fn fetch_cloudflared() -> Option<PathBuf> {
    let (asset, sha) = release_asset()?;
    let dir = own_dir()?;
    let exe = dir.join(if cfg!(windows) {
        "cloudflared.exe"
    } else {
        "cloudflared"
    });
    let url =
        format!("https://github.com/cloudflare/cloudflared/releases/download/{RELEASE}/{asset}");
    log::info!("tunnel: cloudflared is not installed; fetching {url}");
    let t0 = Instant::now();
    let resp = ureq::get(&url)
        .timeout(Duration::from_secs(300))
        .call()
        .map_err(|e| log::warn!("tunnel: cloudflared could not be fetched: {e}"))
        .ok()?;
    let mut data = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(resp.into_reader(), 200 << 20),
        &mut data,
    )
    .map_err(|e| log::warn!("tunnel: cloudflared download broke off: {e}"))
    .ok()?;
    {
        use sha2::{Digest, Sha256};
        let got: String = Sha256::digest(&data)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if got != sha {
            log::warn!(
                "tunnel: {asset} does not match its published SHA-256 ({got}); not installed"
            );
            return None;
        }
    }
    let bin = if asset.ends_with(".tgz") {
        let mut raw = Vec::new();
        std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&data[..]), &mut raw)
            .map_err(|e| log::warn!("tunnel: {asset}: {e}"))
            .ok()?;
        tar_entry(&raw, "cloudflared")?
    } else {
        data
    };
    if bin.len() < 1 << 20 {
        log::warn!(
            "tunnel: {asset} is too small ({} bytes) to be cloudflared",
            bin.len()
        );
        return None;
    }
    std::fs::create_dir_all(&dir).ok()?;
    let tmp = exe.with_extension("part");
    std::fs::write(&tmp, &bin).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
    }
    std::fs::rename(&tmp, &exe).ok()?;
    std::fs::write(dir.join(VERIFIED), format!("{RELEASE} {asset} {sha}\n")).ok()?;
    log::info!(
        "tunnel: cloudflared installed at {} ({:.1} MB in {:.1} s)",
        exe.display(),
        bin.len() as f64 / 1e6,
        t0.elapsed().as_secs_f32()
    );
    Some(exe)
}

/// The file `name` (by its last path component) out of a tar archive.
fn tar_entry(tar: &[u8], name: &str) -> Option<Vec<u8>> {
    let mut at = 0;
    while at + 512 <= tar.len() {
        let h = &tar[at..at + 512];
        if h.iter().all(|b| *b == 0) {
            return None;
        }
        let path = String::from_utf8_lossy(&h[..100])
            .trim_end_matches('\0')
            .to_string();
        let size = usize::from_str_radix(
            String::from_utf8_lossy(&h[124..136]).trim_matches(|c: char| c == '\0' || c == ' '),
            8,
        )
        .ok()?;
        let body = at + 512;
        if h[156] == b'0' || h[156] == 0 {
            if path.rsplit('/').next() == Some(name) {
                return tar.get(body..body + size).map(|b| b.to_vec());
            }
        }
        at = body + size.div_ceil(512) * 512;
    }
    None
}

/// The host's tunnel windows, and the timeouts it shares with the joining game.
pub mod timing {
    use std::time::Duration;

    /// No address from cloudflared within this after it was started (cloudflared already
    /// installed: a download comes before, and counts nowhere): it is started again.
    pub const URL_TIMEOUT: Duration = Duration::from_secs(45);
    /// No connection to Cloudflare's edge within this after the start: started again.
    pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(60);
    /// How long a connected tunnel is checked from outside before it is published anyway.
    pub const VERIFY_WINDOW: Duration = Duration::from_secs(40);
    /// The checks of a published tunnel; after a failed one the next comes sooner.
    pub const PROBE_EVERY: Duration = Duration::from_secs(60);
    pub const REPROBE_AFTER_FAILURE: Duration = Duration::from_secs(15);
    /// Failed checks in a row, of a tunnel that answered before, before it is replaced.
    pub const FAILS_TO_RESTART: u32 = 3;
    /// The pause before the first replacement (doubled per failure in a row, ±20 %).
    pub const BACKOFF_BASE: Duration = Duration::from_secs(10);
    /// The HTTP timeouts: a check from outside, a post to the relay, a lookup on it.
    pub const PROBE_TIMEOUT: Duration = Duration::from_secs(6);
    pub const POST_TIMEOUT: Duration = Duration::from_secs(6);
    pub const LOOKUP_TIMEOUT: Duration = Duration::from_secs(8);
    /// A post the relay did not take is tried again after this.
    pub const RETRY_PUBLISH: Duration = Duration::from_secs(30);
    /// Failed posts a joining game still waits out (more: the relay is down, and the host
    /// keeps trying while the game gives up).
    pub const POST_RETRIES_COVERED: u32 = 2;
    /// The worker's steps between those (a second each) and clocks.
    pub const STEP_SLACK: Duration = Duration::from_secs(4);
    /// The most a joining game waits between two lookups (they start at 2 s and double).
    pub const LOOKUP_EVERY_MAX: Duration = Duration::from_secs(8);

    /// The longest from cloudflared's start to its address being on the relay: connected
    /// at the last moment, checked for the whole window (the last check running out its
    /// timeout), then posted - the first post and `POST_RETRIES_COVERED` more failing.
    pub const FIRST_POST_WITHIN: Duration = CONNECT_TIMEOUT
        .saturating_add(VERIFY_WINDOW)
        .saturating_add(PROBE_TIMEOUT)
        .saturating_add(POST_TIMEOUT)
        .saturating_add(
            RETRY_PUBLISH
                .saturating_add(POST_TIMEOUT)
                .saturating_mul(POST_RETRIES_COVERED),
        )
        .saturating_add(STEP_SLACK);
    /// The longest from a tunnel's end (cloudflared exited) to its replacement's post: the
    /// first backoff at its longest (+20 %), then a start.
    pub const REPLACED_WITHIN: Duration = BACKOFF_BASE
        .saturating_add(Duration::from_secs(2))
        .saturating_add(FIRST_POST_WITHIN);
    /// The longest for a tunnel that stopped answering to be noticed (a check at most
    /// `PROBE_EVERY` after, then the faster ones, each running out its timeout) and replaced.
    pub const RECOVERED_WITHIN: Duration = PROBE_EVERY
        .saturating_add(PROBE_TIMEOUT)
        .saturating_add(
            REPROBE_AFTER_FAILURE
                .saturating_add(PROBE_TIMEOUT)
                .saturating_mul(FAILS_TO_RESTART - 1),
        )
        .saturating_add(REPLACED_WITHIN);
}

/// How cloudflared reaches Cloudflare's edge. `Auto` is cloudflared's own choice (QUIC,
/// falling back by itself); `Http2` is asked for after a tunnel that never connected, for
/// networks that drop UDP to the edge without refusing it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transport {
    Auto,
    Http2,
}

/// What went wrong last in cloudflared's own words, sorted, for the log and the launcher (no
/// addresses: cloudflared's lines name the edge's and this machine's).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TunnelFault {
    /// Cloudflare refused another quick tunnel for now (HTTP 429).
    RateLimited,
    /// A name did not resolve (the network's DNS, or no network).
    Dns,
    /// QUIC to the edge failed (UDP blocked or throttled).
    Quic,
    /// Any other error line.
    Other,
}

impl TunnelFault {
    pub fn as_str(self) -> &'static str {
        match self {
            TunnelFault::RateLimited => "rate limited by Cloudflare",
            TunnelFault::Dns => "DNS lookup failed",
            TunnelFault::Quic => "QUIC to Cloudflare failed",
            TunnelFault::Other => "cloudflared reported an error",
        }
    }
}

/// The kind of error a line of cloudflared's log tells, if it tells one.
pub(crate) fn fault_of(line: &str) -> Option<TunnelFault> {
    if !(line.contains("ERR") || line.contains("error") || line.contains("failed")) {
        return None;
    }
    let l = line.to_ascii_lowercase();
    Some(if l.contains("429") || l.contains("too many requests") {
        TunnelFault::RateLimited
    } else if l.contains("no such host") || l.contains("dns") || l.contains("lookup") {
        TunnelFault::Dns
    } else if l.contains("quic") {
        TunnelFault::Quic
    } else {
        TunnelFault::Other
    })
}

/// The service that opens a named tunnel when quick tunnels do not work (`services/tunnels`).
const SERVICE: &str = "https://tunnels.openomsi.org";

pub(crate) fn ask_service(path: &str, body: &str) -> Result<ureq::Response, Box<ureq::Error>> {
    let base = omsi_cfg::flags::OMSI_TUNNEL_URL
        .live_var()
        .unwrap_or_else(|_| SERVICE.to_string());
    let wait = match path {
        "/v1/close" | "/v1/code/drop" => 4,
        "/v1/open" => 30,
        _ => 10,
    };
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(wait))
        .user_agent("openOMSI")
        .build()
        .post(&format!("{}{path}", base.trim_end_matches('/')))
        .set("Content-Type", "application/json")
        .send_string(body)
        .map_err(Box::new)
}

fn service(path: &str, body: &str) -> Result<String, String> {
    ask_service(path, body)
        .map_err(|e| match *e {
            ureq::Error::Status(code, _) => format!("the backup service answered HTTP {code}"),
            ureq::Error::Transport(t) => format!("no backup service ({})", t.kind()),
        })?
        .into_string()
        .map_err(|e| e.to_string())
}

/// A named tunnel the service opened for us, closed when dropped.
#[derive(serde::Deserialize)]
struct Backup {
    name: String,
    key: String,
    url: String,
    token: String,
}

impl Backup {
    fn open() -> Result<Backup, String> {
        serde_json::from_str::<Backup>(&service("/v1/open", "{}")?)
            .ok()
            .filter(|b| b.url.starts_with("https://"))
            .ok_or_else(|| "the backup service's answer is not a tunnel".into())
    }
}

impl Drop for Backup {
    fn drop(&mut self) {
        let _ = service(
            "/v1/close",
            &serde_json::json!({ "name": self.name, "key": self.key }).to_string(),
        );
    }
}

/// What carries a tunnel.
enum Way {
    Cloudflared(Child),
    /// openOMSI's relay, and the session as it was opened there.
    Relay {
        agent: omsi_relay::agent::Agent,
        state: omsi_relay::agent::State,
    },
}

/// A running tunnel; the process goes with it.
pub struct Tunnel {
    way: Way,
    /// The public address, once cloudflared has said it.
    pub url: Arc<Mutex<Option<String>>>,
    /// cloudflared registered a connection to Cloudflare's edge (the address alone comes
    /// before: it is handed out first, and may never carry anything).
    pub connected: Arc<AtomicBool>,
    /// The last kind of error cloudflared logged.
    pub fault: Arc<Mutex<Option<TunnelFault>>>,
    pub transport: Transport,
    pid_file: Option<PathBuf>,
    /// (dropped after `drop` has stopped cloudflared)
    _backup: Option<Backup>,
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        if let Way::Cloudflared(child) = &mut self.way {
            let _ = child.kill();
            let _ = child.wait();
        }
        // (this tunnel's own file: a replacement started before this one was dropped keeps its)
        if let Some(p) = &self.pid_file {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// The file an older game kept the one tunnel's process id in (`~/.openomsi/cloudflared.pid`).
fn legacy_pid_file() -> Option<PathBuf> {
    omsi_cfg::folders::user_dir().map(|d| d.join("cloudflared.pid"))
}

/// Where a running tunnel's process id is kept, with the game's that started it:
/// `~/.openomsi/cloudflared-<pid>.pid` holding `<pid> <game's pid>`. One per tunnel, so a
/// second game (a server and a player's game on one computer) never takes the other's.
fn pid_file(child: u32) -> Option<PathBuf> {
    omsi_cfg::folders::user_dir().map(|d| d.join(format!("cloudflared-{child}.pid")))
}

/// The tunnel and owner process ids in a pid file's text (an older game's: the tunnel's alone).
pub(crate) fn parse_pid_file(text: &str) -> Option<(u32, Option<u32>)> {
    let mut it = text.split_whitespace();
    let child = it.next()?.parse().ok()?;
    let owner = it.next().and_then(|o| o.parse().ok());
    Some((child, owner))
}

/// Whether a process `pid` runs, and its name contains `name` (when given): a process id is
/// reused, the check keeps another program safe.
fn process_running(pid: u32, name: Option<&str>) -> bool {
    #[cfg(unix)]
    {
        let out = Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "comm="])
            .stderr(Stdio::null())
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();
        !out.is_empty() && name.is_none_or(|n| out.contains(n))
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let out = Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).to_ascii_lowercase())
            .unwrap_or_default();
        out.contains(&format!("\"{pid}\"")) && name.is_none_or(|n| out.contains(n))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (pid, name);
        false
    }
}

fn stop_process(pid: u32) {
    #[cfg(unix)]
    let _ = Command::new("kill").arg(pid.to_string()).status();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/F"])
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .status();
    }
    #[cfg(not(any(unix, windows)))]
    let _ = pid;
}

/// A cloudflared an earlier game left running (it was killed, or crashed before it could
/// stop its tunnel): stopped before a new one starts. Only when the game that started it
/// has ended (another game's tunnel is left alone) and it is still a cloudflared.
fn kill_stale() {
    let mut files: Vec<PathBuf> = legacy_pid_file().into_iter().collect();
    if let Some(dir) = omsi_cfg::folders::user_dir() {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            files.extend(rd.filter_map(Result::ok).map(|e| e.path()).filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("cloudflared-") && n.ends_with(".pid"))
            }));
        }
    }
    let me = std::process::id();
    for p in files {
        let Some((pid, owner)) = std::fs::read_to_string(&p)
            .ok()
            .and_then(|s| parse_pid_file(&s))
        else {
            let _ = std::fs::remove_file(&p);
            continue;
        };
        // (this game's own tunnels are its to stop; another game still running keeps its)
        if owner.is_some_and(|o| o == me || process_running(o, None)) {
            continue;
        }
        let _ = std::fs::remove_file(&p);
        if process_running(pid, Some("cloudflared")) {
            log::info!("tunnel: stopping the cloudflared an earlier game left running (pid {pid})");
            stop_process(pid);
        }
    }
}

/// The launcher shows the reason, perhaps on a stream: the path, which often holds the
/// player's name, is for the log only.
fn not_started(bin: &Path, e: &std::io::Error) -> String {
    log::warn!("tunnel: {} could not be started: {e}", bin.display());
    format!("cloudflared could not be started: {e}")
}

/// openOMSI's own relay (docs/RELAY.md).
pub const RELAY: &str = "relay.openomsi.net:27000";

/// The relay a dedicated server's server.cfg names (`relay`).
static SERVER_RELAY: Mutex<Option<String>> = Mutex::new(None);

/// The session of this process is reached through this relay before a Cloudflare tunnel is
/// tried (a dedicated server's `relay`; None: no relay).
pub fn use_relay(address: Option<String>) {
    *SERVER_RELAY.lock().unwrap_or_else(|e| e.into_inner()) = address;
}

/// The relay to try before a Cloudflare tunnel, if any: `OMSI_RELAY`, else the server's own
/// setting. A game that hosts uses none unless the variable is set.
pub fn relay() -> Option<String> {
    let set = || {
        SERVER_RELAY
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    };
    omsi_cfg::flags::OMSI_RELAY.live_var().ok().or_else(set)
}

impl Tunnel {
    /// Start a quick tunnel to `http://127.0.0.1:<port>` (cloudflared fetched first when it
    /// is not installed: this may take a while). None when there is no cloudflared.
    pub fn start(port: u16) -> Option<Tunnel> {
        Self::start_with(port, Transport::Auto).ok()
    }

    /// `start`, over `transport`; why not when it cannot.
    pub fn start_with(port: u16, transport: Transport) -> Result<Tunnel, String> {
        let bin = ensure_cloudflared().ok_or("cloudflared is not available")?;
        Self::run(bin, port, transport, None)
    }

    /// A named tunnel of the backup service instead of a quick one.
    pub fn start_backup(port: u16, transport: Transport) -> Result<Tunnel, String> {
        let bin = ensure_cloudflared().ok_or("cloudflared is not available")?;
        Self::run(bin, port, transport, Some(Backup::open()?))
    }

    /// The session on openOMSI's relay (`relay`) instead of a Cloudflare tunnel: `game` is
    /// its UDP and TCP port, `web` its gateway's. Err without one, or when it has no place.
    pub fn start_relay(game: u16, web: u16) -> Result<Tunnel, String> {
        use omsi_relay::agent::{Agent, Local, State, web_address};
        use std::net::{SocketAddr, ToSocketAddrs};
        let relay = relay().ok_or("no relay is set")?;
        let host = relay.rsplit_once(':').map_or(relay.as_str(), |r| r.0);
        let addr = relay
            .to_socket_addrs()
            .map_err(|e| format!("{relay}: {e}"))?
            .find(|a| a.is_ipv4())
            .ok_or_else(|| format!("{relay} has no IPv4 address"))?;
        let at = |port| SocketAddr::from(([127, 0, 0, 1], port));
        let local = Local {
            game: at(game),
            mods: at(game),
            web: at(web),
        };
        // (the session sees such a player at a 127.0.0.1 address: bans and limits go by the
        // player's own, as behind the gateway)
        let meet = Arc::new(|local, ip| {
            log::info!("relay: a player on {local}");
            Box::new(crate::ws::GatewayClient::register(local, ip)) as Box<dyn std::any::Any + Send>
        });
        let agent = Agent::start(addr, local, meet).map_err(|e| e.to_string())?;
        let until = Instant::now() + Duration::from_secs(6);
        let state = loop {
            match agent.state() {
                State::Refused(why) => return Err(why.into()),
                s @ State::Open { .. } => break s,
                State::Connecting if Instant::now() > until => {
                    return Err(format!("{relay} does not answer"));
                }
                State::Connecting => std::thread::sleep(Duration::from_millis(50)),
            }
        };
        let url = match &state {
            State::Open { port, id } => web_address(host, id, *port),
            _ => unreachable!("the loop ends with an open session"),
        };
        log::info!("relay: the session is at {url}");
        Ok(Tunnel {
            way: Way::Relay { agent, state },
            url: Arc::new(Mutex::new(Some(url))),
            connected: Arc::new(AtomicBool::new(true)),
            fault: Default::default(),
            transport: Transport::Auto,
            pid_file: None,
            _backup: None,
        })
    }

    fn run(
        bin: PathBuf,
        port: u16,
        transport: Transport,
        backup: Option<Backup>,
    ) -> Result<Tunnel, String> {
        kill_stale();
        let mut command = Command::new(&bin);
        command.args(["tunnel", "--no-autoupdate"]);
        if transport == Transport::Http2 {
            command.args(["--protocol", "http2"]);
        }
        command
            .args(["--url", &format!("http://127.0.0.1:{port}")])
            .args(backup.is_some().then_some("run"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        if let Some(b) = &backup {
            // (not an argument: other users of the machine can read those)
            command.env("TUNNEL_TOKEN", &b.token);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = command.spawn().map_err(|e| not_started(&bin, &e))?;
        let url = Arc::new(Mutex::new(None));
        let connected = Arc::new(AtomicBool::new(false));
        let fault = Arc::new(Mutex::new(None));
        let Some(stderr) = child.stderr.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("cloudflared's log could not be read".into());
        };
        let (u, c, f) = (url.clone(), connected.clone(), fault.clone());
        let named = backup.as_ref().map(|b| b.url.clone());
        let reader = std::thread::Builder::new()
            .name("tunnel log".into())
            .spawn(move || {
                let mut said: Option<TunnelFault> = None;
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    if let Some(found) = trycloudflare_url(&line) {
                        let mut url = u.lock().unwrap_or_else(|e| e.into_inner());
                        if named.is_none() && url.is_none() {
                            log::info!("tunnel: cloudflared was given {found}");
                            *url = Some(found);
                        }
                    } else if line.contains("Registered tunnel connection") {
                        if let Some(n) = named.as_ref().filter(|_| !c.load(Ordering::Relaxed)) {
                            // (a new name takes some 4 s to appear, and a resolver asked before
                            // that remembers it as missing for half an hour)
                            std::thread::sleep(Duration::from_secs(20));
                            *u.lock().unwrap_or_else(|e| e.into_inner()) = Some(n.clone());
                        }
                        if !c.swap(true, Ordering::Relaxed) {
                            log::info!("tunnel: connected to Cloudflare's edge");
                        }
                    } else if let Some(kind) = fault_of(&line) {
                        // (once per kind in a row at warn; the line itself, which names
                        // addresses, only at debug)
                        if said != Some(kind) {
                            log::warn!("tunnel: {}", kind.as_str());
                            said = Some(kind);
                        }
                        log::debug!("tunnel: {line}");
                        *f.lock().unwrap_or_else(|e| e.into_inner()) = Some(kind);
                    }
                }
            });
        if let Err(e) = reader {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("cloudflared's log could not be read: {e}"));
        }
        log::info!(
            "tunnel: {} started for port {port}{}",
            bin.display(),
            if transport == Transport::Http2 {
                " over HTTP/2"
            } else {
                ""
            }
        );
        let pid_file = pid_file(child.id());
        if let Some(p) = &pid_file {
            let _ = std::fs::write(p, format!("{} {}", child.id(), std::process::id()));
        }
        Ok(Tunnel {
            way: Way::Cloudflared(child),
            url,
            connected,
            fault,
            transport,
            pid_file,
            _backup: backup,
        })
    }

    /// Whether cloudflared still runs (it ends when Cloudflare drops a quick tunnel, or the
    /// network went away for long).
    pub fn alive(&mut self) -> bool {
        match &mut self.way {
            Way::Cloudflared(child) => matches!(child.try_wait(), Ok(None)),
            Way::Relay { agent, state } => agent.state() == *state,
        }
    }

    /// Whether cloudflared has registered a connection to Cloudflare's edge.
    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }

    /// The address cloudflared was given, if it said it yet.
    pub fn current_url(&self) -> Option<String> {
        self.url.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The last kind of error cloudflared logged.
    pub fn last_fault(&self) -> Option<TunnelFault> {
        *self.fault.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Wait up to `wait` for the address.
    pub fn wait_url(&self, wait: Duration) -> Option<String> {
        let t0 = Instant::now();
        while t0.elapsed() < wait {
            if let Some(u) = self.current_url() {
                return Some(u);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        None
    }
}

/// `host:port` of the relay a session's address `url` is on, for the game's own datagrams.
pub fn relay_udp(url: &str) -> Option<String> {
    omsi_relay::agent::udp_of(url)
}

/// Why a tunnel's check from outside (`check`) failed, kept apart for the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProbeError {
    Dns,
    /// Cloudflare answered with an HTTP error (502/530: nothing behind the name; 429).
    Http(u16),
    /// Something answered, but not as this session.
    NotThisSession,
    Network(String),
}

impl std::fmt::Display for ProbeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProbeError::Dns => f.write_str("the tunnel's name does not resolve (yet)"),
            ProbeError::Http(code) => write!(f, "HTTP {code} through the tunnel"),
            ProbeError::NotThisSession => {
                f.write_str("the tunnel answers, but not as this session")
            }
            ProbeError::Network(e) => write!(f, "the tunnel cannot be reached ({e})"),
        }
    }
}

/// Whether two status pages are the same session's: the same name, map and version, read
/// the way a joining game reads them.
pub(crate) fn same_session(ours: &crate::ws::ServerInfo, seen: &crate::ws::ServerInfo) -> bool {
    let Some(ours) = crate::ws::ServerInfo::from_json(&ours.to_json()) else {
        return false;
    };
    ours.name == seen.name && ours.map == seen.map && ours.version == seen.version
}

/// Ask `url`'s `/status` from outside (through Cloudflare, as a joining game would) and
/// whether it is this session's (`ours`, the gateway's own status).
pub fn check(url: &str, ours: &crate::ws::ServerInfo) -> Result<(), ProbeError> {
    let agent = crate::ws::ask::agent(timing::PROBE_TIMEOUT);
    let body = match agent.get(&format!("{url}/status")).call() {
        Ok(r) => crate::ws::ask::text(r).map_err(|e| ProbeError::Network(e.kind().to_string()))?,
        Err(ureq::Error::Status(code, _)) => return Err(ProbeError::Http(code)),
        Err(ureq::Error::Transport(t)) => {
            return Err(match t.kind() {
                ureq::ErrorKind::Dns => ProbeError::Dns,
                // (the kind alone: the message may name this machine's addresses)
                k => ProbeError::Network(k.to_string()),
            });
        }
    };
    let seen = crate::ws::ServerInfo::from_json(&body).ok_or(ProbeError::NotThisSession)?;
    same_session(ours, &seen)
        .then_some(())
        .ok_or(ProbeError::NotThisSession)
}

/// The `https://….trycloudflare.com` address in a line of cloudflared's log: the name alone,
/// not the address of a page there.
fn trycloudflare_url(line: &str) -> Option<String> {
    let start = line.find("https://")?;
    let rest = &line[start..];
    let end = rest
        .find(|c: char| c.is_whitespace() || c == '|' || c == '"')
        .unwrap_or(rest.len());
    let u = &rest[..end];
    let name = u["https://".len()..].strip_suffix(".trycloudflare.com")?;
    let plain = name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    (plain && !name.is_empty() && name != "api").then(|| u.to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn url_in_log() {
        let l = "2026-09-26T10:00:00Z INF |  https://quiet-river-sample-words.trycloudflare.com                                   |";
        assert_eq!(
            super::trycloudflare_url(l).as_deref(),
            Some("https://quiet-river-sample-words.trycloudflare.com")
        );
        assert_eq!(
            super::trycloudflare_url("https://api.trycloudflare.com/tunnel"),
            None
        );
        for page in [
            "ERR Request failed dest=https://a-b.trycloudflare.com/x.trycloudflare.com type=http",
            "ERR Request failed dest=https://a-b.trycloudflare.com/status?x=.trycloudflare.com",
            "ERR Request failed dest=https://a-b.trycloudflare.com/status",
        ] {
            assert_eq!(super::trycloudflare_url(page), None, "{page}");
        }
    }

    #[test]
    fn faults_are_sorted_without_their_addresses() {
        use super::{TunnelFault, fault_of};
        assert_eq!(
            fault_of("ERR Error unmarshaling QuickTunnel response: 429 Too Many Requests"),
            Some(TunnelFault::RateLimited)
        );
        assert_eq!(
            fault_of("ERR failed to dial to edge with quic: timeout: no recent network activity"),
            Some(TunnelFault::Quic)
        );
        assert_eq!(
            fault_of(
                "ERR Failed to fetch features: lookup cfd-features.argotunnel.com: no such host"
            ),
            Some(TunnelFault::Dns)
        );
        assert_eq!(
            fault_of("INF Registered tunnel connection connIndex=0"),
            None
        );
        assert_eq!(fault_of("INF Starting metrics server"), None);
        assert!(!TunnelFault::Quic.as_str().contains('.'));
    }

    #[test]
    fn a_status_is_this_sessions_by_name_map_and_version() {
        let ours = crate::ws::ServerInfo {
            name: "Zoë's \"game\"".into(),
            map: "Grundorf".into(),
            version: "0.1.2".into(),
            players: 1,
            ..Default::default()
        };
        let mut seen = crate::ws::ServerInfo::from_json(&ours.to_json()).unwrap();
        seen.players = 5;
        assert!(super::same_session(&ours, &seen));
        seen.map = "Spandau".into();
        assert!(!super::same_session(&ours, &seen));
    }

    #[test]
    fn a_cloudflared_that_does_not_start_tells_no_path() {
        let bin = std::path::Path::new("/home/somebody/.openomsi/bin/cloudflared");
        let e = std::process::Command::new(bin).spawn().unwrap_err();
        let why = super::not_started(bin, &e);
        assert!(
            why.starts_with("cloudflared could not be started: "),
            "{why}"
        );
        assert!(!why.contains("somebody"), "{why}");
    }

    #[test]
    fn pid_files_name_their_game() {
        assert_eq!(super::parse_pid_file("4242 17\n"), Some((4242, Some(17))));
        // (an older game's file: the tunnel's id alone)
        assert_eq!(super::parse_pid_file("4242"), Some((4242, None)));
        assert_eq!(super::parse_pid_file("cloudflared"), None);
        assert_eq!(super::parse_pid_file(""), None);
    }
}
