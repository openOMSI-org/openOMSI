#[cfg(unix)]
use omsi_relay::server::{Config, Relay};
#[cfg(unix)]
use tokio::signal::unix::{SignalKind, signal};

#[cfg(unix)]
fn number(name: &str, default: u64) -> u64 {
    match std::env::var(name) {
        Ok(v) => v
            .parse()
            .unwrap_or_else(|_| panic!("{name} is not a number: {v}")),
        Err(_) => default,
    }
}

#[cfg(unix)]
#[tokio::main]
async fn main() -> std::io::Result<()> {
    let d = Config::default();
    let relay = Relay::bind(Config {
        state: std::env::var_os("STATE_DIRECTORY").map(Into::into),
        game_rate: number("RELAY_GAME_RATE", d.game_rate),
        file_rate: number("RELAY_FILE_RATE", d.file_rate),
        monthly: number("RELAY_MONTHLY_BYTES", d.monthly),
        ..d
    })?;
    eprintln!("relay on {}", relay.control_addr()?);
    let mut term = signal(SignalKind::terminate())?;
    let r = tokio::select! {
        r = relay.clone().run() => r,
        _ = term.recv() => Ok(()),
        _ = tokio::signal::ctrl_c() => Ok(()),
    };
    relay.save();
    r
}

#[cfg(not(unix))]
fn main() {
    eprintln!("the relay runs on Linux");
}
