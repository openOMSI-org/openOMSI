//! `relay-agent <relay:27000> <game's UDP port> <its web port>`: puts a running openOMSI session
//! or dedicated server on the relay.

use omsi_relay::agent::{Agent, Local, State, web_address};
use std::net::ToSocketAddrs;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [relay, game, web] = &args[..] else {
        return Err("usage: relay-agent <relay:27000> <game port> <web port>".into());
    };
    let all: Vec<_> = relay.to_socket_addrs()?.collect();
    let addr = *all
        .iter()
        .find(|a| a.is_ipv4())
        .or(all.first())
        .ok_or("no such relay")?;
    let at = |p: &str| p.parse().map(|p: u16| ([127, 0, 0, 1], p).into());
    let local = Local {
        game: at(game)?,
        mods: at(game)?,
        web: at(web)?,
    };
    let agent = Agent::start(addr, local, std::sync::Arc::new(|_, _| Box::new(())))?;
    let host = relay.rsplit_once(':').map_or(relay.as_str(), |r| r.0);
    let mut said = State::Connecting;
    loop {
        let s = agent.state();
        if s != said {
            match &s {
                State::Open { port, id } => {
                    // (the address, not the name: the game takes a name of openomsi.net for a web one)
                    println!(
                        "players join at {}:{port}  or  {}",
                        addr.ip(),
                        web_address(host, id, *port)
                    )
                }
                State::Refused(why) => println!("{why}; asking again in a minute"),
                State::Connecting => {}
            }
            said = s;
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
}
