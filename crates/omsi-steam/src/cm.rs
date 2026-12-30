//! A connection to one of Steam's connection managers (CM) over a WebSocket.
//!
//! Every WebSocket message is one packet: the message type (`EMsg`, with the high bit set for
//! a protobuf message), the length of the protobuf header (`CMsgProtoBufHeader`), the header,
//! then the body. A reply to a request carries the request's `jobid_source` as its
//! `jobid_target`; everything else (the licence list after logon, say) is kept in a queue
//! until it is asked for. `EMsg::Multi` packs several packets, gzipped when large.
//! TLS is the WebSocket's own (`wss://`), so there is no channel encryption of Steam's own.

use crate::proto::{Msg, Writer};
use anyhow::{Result, anyhow, bail};
use std::collections::VecDeque;
use std::io::Read;
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

/// The `EMsg` values used here (SteamKit2's `EMsg` enum).
pub mod emsg {
    pub const MULTI: u32 = 1;
    pub const SERVICE_METHOD_RESPONSE: u32 = 147;
    pub const SERVICE_METHOD_CALL_FROM_CLIENT: u32 = 151;
    pub const CLIENT_HEART_BEAT: u32 = 703;
    pub const CLIENT_LOG_ON_RESPONSE: u32 = 751;
    pub const CLIENT_LOGGED_OFF: u32 = 757;
    pub const CLIENT_LICENSE_LIST: u32 = 780;
    pub const CLIENT_GET_APP_OWNERSHIP_TICKET: u32 = 857;
    pub const CLIENT_GET_DEPOT_DECRYPTION_KEY: u32 = 5438;
    pub const CLIENT_LOGON: u32 = 5514;
    pub const CLIENT_PICS_PRODUCT_INFO_REQUEST: u32 = 8903;
    pub const CLIENT_PICS_ACCESS_TOKEN_REQUEST: u32 = 8905;
    pub const SERVICE_METHOD_CALL_FROM_CLIENT_NON_AUTHED: u32 = 9804;
    pub const CLIENT_HELLO: u32 = 9805;
}

/// Steam's protocol version, sent with the hello and the logon.
pub const PROTOCOL_VERSION: u32 = 65580;
const PROTO_MASK: u32 = 0x8000_0000;
/// How long a request may wait for its reply.
pub const TIMEOUT: Duration = Duration::from_secs(30);

/// One packet from the server.
#[derive(Debug)]
pub struct Packet {
    pub emsg: u32,
    pub steamid: u64,
    pub session: i32,
    pub job_target: u64,
    pub eresult: i32,
    pub error: String,
    pub body: Vec<u8>,
}

impl Packet {
    fn parse(data: &[u8]) -> Result<Option<Self>> {
        if data.len() < 8 {
            bail!("packet too short ({} bytes)", data.len());
        }
        let raw = u32::from_le_bytes(data[0..4].try_into().unwrap());
        if raw & PROTO_MASK == 0 {
            // (an old struct-headed message: nothing used here is one)
            return Ok(None);
        }
        let hlen = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
        let header = data
            .get(8..8 + hlen)
            .ok_or_else(|| anyhow!("packet header cut short"))?;
        let h = Msg::parse(header)?;
        Ok(Some(Self {
            emsg: raw & !PROTO_MASK,
            steamid: h.u64(1),
            session: h.i32(2),
            job_target: if h.has(11) { h.u64(11) } else { u64::MAX },
            eresult: h.i32_or(13, 2),
            error: h.str(14),
            body: data[8 + hlen..].to_vec(),
        }))
    }

    /// The body as a message.
    pub fn msg(&self) -> Result<Msg<'_>> {
        Msg::parse(&self.body)
    }
}

pub struct Cm {
    ws: WebSocket<MaybeTlsStream<TcpStream>>,
    /// The socket under the TLS, kept to change its read timeout.
    sock: TcpStream,
    pub steamid: u64,
    pub session: i32,
    pub cell_id: u32,
    next_job: u64,
    queue: VecDeque<Packet>,
    heartbeat: Option<Duration>,
    last_beat: Instant,
}

/// The CMs Steam suggests for WebSocket clients, best first.
fn cm_list() -> Result<Vec<String>> {
    let url = "https://api.steampowered.com/ISteamDirectory/GetCMListForConnect/v1/?cellid=0&cmtype=websockets";
    let v = ureq::get(url)
        .timeout(Duration::from_secs(15))
        .call()?
        .into_string()?;
    let v: serde_json::Value = serde_json::from_str(&v)?;
    let list = v["response"]["serverlist"]
        .as_array()
        .ok_or_else(|| anyhow!("Steam sent no list of servers"))?;
    Ok(list
        .iter()
        .filter(|s| s["type"].as_str() == Some("websockets"))
        .filter_map(|s| s["endpoint"].as_str().map(str::to_owned))
        .collect())
}

impl Cm {
    /// Connects to the first CM that answers and says hello.
    pub fn connect() -> Result<Self> {
        crate::ensure_content_downloads_enabled()?;
        let mut last = anyhow!("Steam listed no servers");
        for endpoint in cm_list()?.into_iter().take(6) {
            match Self::connect_to(&endpoint) {
                Ok(cm) => return Ok(cm),
                Err(e) => last = e.context(format!("connecting to {endpoint}")),
            }
        }
        Err(last)
    }

    fn connect_to(endpoint: &str) -> Result<Self> {
        let addr = endpoint
            .to_socket_addrs()?
            .next()
            .ok_or_else(|| anyhow!("{endpoint} has no address"))?;
        let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(10))?;
        tcp.set_read_timeout(Some(Duration::from_secs(15)))?;
        tcp.set_nodelay(true)?;
        let sock = tcp.try_clone()?;
        let url = format!("wss://{endpoint}/cmsocket/");
        let (ws, _) = tungstenite::client_tls(url.as_str(), tcp)
            .map_err(|e| anyhow!("WebSocket handshake: {e}"))?;
        sock.set_read_timeout(Some(Duration::from_millis(500)))?;
        let mut cm = Self {
            ws,
            sock,
            steamid: 0,
            session: 0,
            cell_id: 0,
            next_job: 1,
            queue: VecDeque::new(),
            heartbeat: None,
            last_beat: Instant::now(),
        };
        let mut hello = Writer::new();
        hello.uint(1, PROTOCOL_VERSION as u64);
        cm.send(emsg::CLIENT_HELLO, None, None, &hello.0)?;
        Ok(cm)
    }

    /// Sends a packet; `job` asks for a reply, `method` names a service method.
    pub fn send(
        &mut self,
        emsg: u32,
        job: Option<u64>,
        method: Option<&str>,
        body: &[u8],
    ) -> Result<()> {
        let mut h = Writer::new();
        if self.steamid != 0 {
            h.fixed64(1, self.steamid);
        }
        if self.session != 0 {
            h.int32(2, self.session);
        }
        if let Some(j) = job {
            h.fixed64(10, j);
        }
        if let Some(m) = method {
            h.str(12, m);
        }
        let mut data = Vec::with_capacity(8 + h.0.len() + body.len());
        data.extend_from_slice(&(emsg | PROTO_MASK).to_le_bytes());
        data.extend_from_slice(&(h.0.len() as u32).to_le_bytes());
        data.extend_from_slice(&h.0);
        data.extend_from_slice(body);
        trace(format_args!(
            "-> emsg {emsg} job {job:?} {} {} bytes",
            method.unwrap_or(""),
            body.len()
        ));
        self.ws
            .send(Message::Binary(data.into()))
            .map_err(|_| anyhow!(Disconnected))?;
        Ok(())
    }

    /// Starts sending heartbeats, as the logon reply asks.
    pub fn set_heartbeat(&mut self, every: Duration) {
        self.heartbeat = Some(every);
        self.last_beat = Instant::now();
    }

    fn beat(&mut self) -> Result<()> {
        if let Some(every) = self.heartbeat
            && self.last_beat.elapsed() >= every
        {
            self.last_beat = Instant::now();
            self.send(emsg::CLIENT_HEART_BEAT, None, None, &[])?;
        }
        Ok(())
    }

    /// Reads what the server sent within half a second into the queue.
    fn pump(&mut self) -> Result<()> {
        self.beat()?;
        match self.ws.read() {
            Ok(Message::Binary(data)) => self.take(&data),
            Ok(Message::Close(_)) => bail!(Disconnected),
            Ok(_) => Ok(()),
            Err(tungstenite::Error::Io(e))
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                Ok(())
            }
            Err(
                tungstenite::Error::ConnectionClosed
                | tungstenite::Error::AlreadyClosed
                | tungstenite::Error::Io(_)
                | tungstenite::Error::Protocol(_),
            ) => bail!(Disconnected),
            Err(e) => Err(anyhow!("reading from Steam: {e}")),
        }
    }

    fn take(&mut self, data: &[u8]) -> Result<()> {
        let Some(p) = Packet::parse(data)? else {
            trace(format_args!("<- non-protobuf packet, {} bytes", data.len()));
            return Ok(());
        };
        trace(format_args!(
            "<- emsg {} job {:#x} eresult {} {} bytes",
            p.emsg,
            p.job_target,
            p.eresult,
            p.body.len()
        ));
        match p.emsg {
            emsg::MULTI => {
                let m = p.msg()?;
                let packed = m.bytes(2);
                let body = if m.u32(1) > 0 {
                    let mut out = Vec::with_capacity(m.u32(1) as usize);
                    flate2::read::GzDecoder::new(packed).read_to_end(&mut out)?;
                    out
                } else {
                    packed.to_vec()
                };
                let mut pos = 0;
                while pos + 4 <= body.len() {
                    let n = u32::from_le_bytes(body[pos..pos + 4].try_into().unwrap()) as usize;
                    pos += 4;
                    let part = body
                        .get(pos..pos + n)
                        .ok_or_else(|| anyhow!("Multi packet cut short"))?;
                    pos += n;
                    self.take(part)?;
                }
                Ok(())
            }
            emsg::CLIENT_LOGGED_OFF => {
                let r = p.msg()?.i32_or(1, 2);
                bail!("Steam logged this session off ({})", crate::eresult_name(r))
            }
            _ => {
                self.queue.push_back(p);
                Ok(())
            }
        }
    }

    /// Waits for the first packet `pick` accepts (queued ones first).
    pub fn wait_for(
        &mut self,
        timeout: Duration,
        mut pick: impl FnMut(&Packet) -> bool,
    ) -> Result<Packet> {
        let end = Instant::now() + timeout;
        loop {
            if let Some(i) = self.queue.iter().position(&mut pick) {
                return Ok(self.queue.remove(i).unwrap());
            }
            if Instant::now() >= end {
                bail!("Steam did not answer in {} s", timeout.as_secs());
            }
            self.pump()?;
        }
    }

    /// Keeps the connection alive (heartbeats, pings) for a while without waiting for anything.
    pub fn idle(&mut self, d: Duration) -> Result<()> {
        let end = Instant::now() + d;
        while Instant::now() < end {
            self.pump()?;
        }
        Ok(())
    }

    /// Sends a request and returns its first reply.
    pub fn call(&mut self, emsg: u32, method: Option<&str>, body: &[u8]) -> Result<Packet> {
        let job = self.send_job(emsg, method, body)?;
        self.wait_job(job)
    }

    pub fn send_job(&mut self, emsg: u32, method: Option<&str>, body: &[u8]) -> Result<u64> {
        let job = self.next_job;
        self.next_job += 1;
        self.send(emsg, Some(job), method, body)?;
        Ok(job)
    }

    pub fn wait_job(&mut self, job: u64) -> Result<Packet> {
        self.wait_for(TIMEOUT, |p| p.job_target == job)
    }

    /// Calls a unified service method (`Service.Method#1`) and returns the reply's body;
    /// `authed` once logged on.
    pub fn service(&mut self, method: &str, body: &Writer, authed: bool) -> Result<Vec<u8>> {
        let emsg = if authed {
            emsg::SERVICE_METHOD_CALL_FROM_CLIENT
        } else {
            emsg::SERVICE_METHOD_CALL_FROM_CLIENT_NON_AUTHED
        };
        let p = self.call(emsg, Some(method), &body.0)?;
        if p.eresult != 1 {
            let detail = if p.error.is_empty() {
                String::new()
            } else {
                format!(": {}", p.error)
            };
            bail!(ServiceError {
                method: method.to_owned(),
                eresult: p.eresult,
                detail
            });
        }
        Ok(p.body)
    }

    pub fn close(mut self) {
        let _ = self.ws.close(None);
        let _ = self.ws.flush();
        let _ = self.sock.shutdown(std::net::Shutdown::Both);
    }
}

/// The connection is gone (Steam closes one that is not logged on after a minute).
#[derive(Debug)]
pub struct Disconnected;

impl std::fmt::Display for Disconnected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Steam closed the connection")
    }
}

impl std::error::Error for Disconnected {}

/// Prints the packets when `OMSI_STEAM_TRACE` is set.
fn trace(args: std::fmt::Arguments) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ON.get_or_init(|| std::env::var_os("OMSI_STEAM_TRACE").is_some()) {
        eprintln!("steam: {args}");
    }
}

/// A service method that answered with an error.
#[derive(Debug)]
pub struct ServiceError {
    pub method: String,
    pub eresult: i32,
    pub detail: String,
}

impl std::fmt::Display for ServiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} failed ({}){}",
            self.method,
            crate::eresult_name(self.eresult),
            self.detail
        )
    }
}

impl std::error::Error for ServiceError {}

/// Whether `e` says nothing about the request itself: the connection went away (an app in the
/// background loses it) or Steam was too busy, so asking again on a new one is right.
pub fn lost(e: &anyhow::Error) -> bool {
    // NoConnection, Busy, Timeout, ServiceUnavailable, TryAnotherCM
    e.downcast_ref::<ServiceError>()
        .is_none_or(|s| matches!(s.eresult, 3 | 10 | 16 | 20 | 48))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_verdict_of_steam_ends_a_sign_in() {
        let service = |eresult| {
            anyhow!(ServiceError {
                method: String::new(),
                eresult,
                detail: String::new()
            })
        };
        assert!(lost(&anyhow!(Disconnected)));
        assert!(lost(&anyhow!("Steam did not answer in 30 s")));
        assert!(lost(&service(20)));
        assert!(!lost(&service(9)));
        assert!(!lost(&service(27)));
    }
}
