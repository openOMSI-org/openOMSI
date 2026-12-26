//! Local transport bindings for the badge handshake. Neither a HELLO field nor an HTTP
//! Host/Forwarded header is evidence of which endpoint a gateway owns.

use super::ServerInfo;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

type ClientIdentity = Arc<Mutex<(Option<String>, u64)>>;
type Clients = Mutex<HashMap<SocketAddr, ClientIdentity>>;

fn generation() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

fn clients() -> &'static Clients {
    static CLIENTS: OnceLock<Clients> = OnceLock::new();
    CLIENTS.get_or_init(Default::default)
}

/// None means ordinary UDP; Some(None) means a WebSocket currently without a binding.
pub(crate) fn client_endpoint(local: SocketAddr) -> Option<Option<String>> {
    client_snapshot(local).map(|(endpoint, _)| endpoint)
}

pub(crate) fn client_snapshot(local: SocketAddr) -> Option<(Option<String>, u64)> {
    let identity = clients()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&local)?
        .clone();
    let snapshot = identity.lock().unwrap_or_else(|e| e.into_inner()).clone();
    Some(snapshot)
}

pub(crate) fn client_generation(local: SocketAddr) -> Option<u64> {
    let identity = clients()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&local)?
        .clone();
    let state = identity.lock().unwrap_or_else(|e| e.into_inner());
    state.0.as_ref().map(|_| state.1)
}

pub(super) struct ClientBinding {
    local: SocketAddr,
    identity: ClientIdentity,
}

impl ClientBinding {
    pub(super) fn new(local: SocketAddr, endpoint: Option<String>) -> Self {
        let identity = Arc::new(Mutex::new((endpoint, generation())));
        clients()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(local, identity.clone());
        Self { local, identity }
    }

    pub(super) fn set(&self, endpoint: Option<String>) {
        *self.identity.lock().unwrap_or_else(|e| e.into_inner()) = (endpoint, generation());
    }
}

impl Drop for ClientBinding {
    fn drop(&mut self) {
        let mut all = clients().lock().unwrap_or_else(|e| e.into_inner());
        if all
            .get(&self.local)
            .is_some_and(|v| Arc::ptr_eq(v, &self.identity))
        {
            all.remove(&self.local);
        }
    }
}

// Plain WebSockets use the actual TCP socket address. TLS tunnels use the locally
// requested URL and the independently published tunnel URL, not the edge's IP.
pub(super) fn direct_endpoint(addr: SocketAddr) -> String {
    format!("ws@{addr}")
}

pub(super) fn tunnel_endpoint(url: &str) -> Option<String> {
    let url = super::ws_url(url)?;
    (url.starts_with("wss://") && !url.contains('|') && url.len() <= 256)
        .then(|| format!("wss@{url}"))
}

struct Route {
    target: SocketAddr,
    listener: SocketAddr,
    local_proxy: bool,
    info: Arc<Mutex<ServerInfo>>,
}

fn routes() -> &'static Mutex<HashMap<SocketAddr, Route>> {
    static ROUTES: OnceLock<Mutex<HashMap<SocketAddr, Route>>> = OnceLock::new();
    ROUTES.get_or_init(Default::default)
}

pub(super) struct GatewayBinding(SocketAddr);

impl GatewayBinding {
    pub(super) fn new(
        source: SocketAddr,
        target: SocketAddr,
        listener: SocketAddr,
        local_proxy: bool,
        info: Arc<Mutex<ServerInfo>>,
    ) -> Self {
        routes().lock().unwrap_or_else(|e| e.into_inner()).insert(
            source,
            Route {
                target,
                listener,
                local_proxy,
                info,
            },
        );
        Self(source)
    }
}

impl Drop for GatewayBinding {
    fn drop(&mut self) {
        routes()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.0);
    }
}

/// Some means this datagram came from a registered local gateway socket. Never
/// fall back to raw UDP ownership rules for a gateway connection.
pub(crate) fn gateway_owns(source: SocketAddr, host: SocketAddr, endpoint: &str) -> Option<bool> {
    let all = routes().lock().unwrap_or_else(|e| e.into_inner());
    let route = all.get(&source)?;
    if route.target.port() != host.port() {
        return Some(false);
    }
    let direct = endpoint == direct_endpoint(route.listener);
    let tunnel = route.local_proxy
        && route
            .info
            .lock()
            .ok()
            .and_then(|i| tunnel_endpoint(&i.badge_tunnel_url))
            .is_some_and(|url| url == endpoint);
    Some(direct || tunnel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gateway_only_owns_its_listener_and_locally_published_tunnel() {
        let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let source = socket.local_addr().unwrap();
        let host = "127.0.0.1:34002".parse().unwrap();
        let listener = "127.0.0.1:34003".parse().unwrap();
        let info = Arc::new(Mutex::new(ServerInfo {
            badge_tunnel_url: "https://ours.trycloudflare.com".into(),
            ..Default::default()
        }));
        let guard = GatewayBinding::new(source, host, listener, true, info.clone());
        assert_eq!(
            gateway_owns(source, host, &direct_endpoint(listener)),
            Some(true)
        );
        assert_eq!(
            gateway_owns(source, host, &direct_endpoint(host)),
            Some(false)
        );
        assert_eq!(
            gateway_owns(source, host, "wss@wss://ours.trycloudflare.com/ws"),
            Some(true)
        );
        assert_eq!(
            gateway_owns(source, host, "wss@wss://other.trycloudflare.com/ws"),
            Some(false)
        );
        info.lock().unwrap().badge_tunnel_url.clear();
        assert_eq!(
            gateway_owns(source, host, "wss@wss://ours.trycloudflare.com/ws"),
            Some(false)
        );
        drop(guard);
        assert_eq!(gateway_owns(source, host, &direct_endpoint(listener)), None);
    }

    #[test]
    fn reconnecting_to_the_same_endpoint_requires_a_fresh_welcome() {
        let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let local = socket.local_addr().unwrap();
        let endpoint = "ws@127.0.0.1:34003".to_string();
        let binding = ClientBinding::new(local, Some(endpoint.clone()));
        let first = client_generation(local).unwrap();
        binding.set(None);
        assert_eq!(client_generation(local), None);
        binding.set(Some(endpoint.clone()));
        assert_ne!(client_generation(local), Some(first));
        assert_eq!(client_endpoint(local), Some(Some(endpoint)));
    }
}
