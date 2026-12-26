//! openOMSI's relay: a host without an open port gets a public UDP and TCP port on the relay.
//! `server` runs on the relay, `agent` beside the hosting game.

pub mod agent;
pub mod auth;
pub mod proto;
#[cfg(all(unix, feature = "server"))]
pub mod server;
