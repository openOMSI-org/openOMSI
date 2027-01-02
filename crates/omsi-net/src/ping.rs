//! The players' pings: how long each takes to answer the host (`traffic_table::trip`, a frame
//! at each end included), told to everybody for the player list - and to each player how much
//! longer than at best the way to them takes now, by which their game paces what it sends of
//! its own (`omsi-lan`, `mods/line.rs`).
//!
//! A dedicated server may send away who stays above a limit. Only what is surely the player's
//! own line counts: not while mods go to or come from them (that is what fills it then), and
//! not while nobody else is below the limit (then it is the server's line, or there is nobody
//! to disturb).

use super::*;

/// The players are told this often (s), and of everybody's ping every so many times.
const EVERY: f32 = 0.5;
const LIST_EVERY: u32 = 4;
/// What a client was told holds this long (s).
const HOLDS: f32 = 3.0;

/// Who takes longer than `ms` to answer, for `after` seconds on end, is sent away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PingLimit {
    pub ms: u32,
    pub after: u32,
}

/// Since when (s) a player has been above the limit, and whether they were told.
#[derive(Debug, Clone, Copy)]
struct Over {
    since: f64,
    warned: bool,
}

#[derive(Default)]
pub(super) struct Pings {
    limit: Option<PingLimit>,
    over: HashMap<u32, Over>,
    /// Addresses mods go to or come from now (host).
    busy: Vec<std::net::IpAddr>,
    acc: f32,
    turns: u32,
    /// What the host told (client): everybody's ping (ms), and how much longer than at best
    /// the way to it takes (s).
    told: HashMap<u32, u32>,
    way: Option<(Instant, Option<f64>)>,
}

/// What is to be done about a player's ping.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Warn(u32, u32),
    SendAway(u32, u32),
}

impl Pings {
    /// `all`: each player, their ping if known, and whether mods fill their line now.
    fn judge(&mut self, now: f64, all: &[(u32, Option<u32>, bool)]) -> Vec<Verdict> {
        let Some(limit) = self.limit else {
            self.over.clear();
            return Vec::new();
        };
        let fine = all.iter().any(|(_, p, _)| p.is_some_and(|p| p <= limit.ms));
        let mut out = Vec::new();
        for (id, ping, busy) in all {
            let Some(ping) = ping.filter(|p| *p > limit.ms && fine && !busy) else {
                self.over.remove(id);
                continue;
            };
            let o = self.over.entry(*id).or_insert(Over {
                since: now,
                warned: false,
            });
            let long = now - o.since;
            if long >= f64::from(limit.after) {
                out.push(Verdict::SendAway(*id, ping));
            } else if !o.warned && long >= f64::from(limit.after) / 2.0 {
                o.warned = true;
                out.push(Verdict::Warn(*id, ping));
            }
        }
        self.over.retain(|id, _| all.iter().any(|a| a.0 == *id));
        out
    }
}

impl LanSession {
    /// How long player `id` takes to answer the host (ms); `None` for the host itself, and
    /// while nothing is known.
    pub fn ping(&self, id: u32) -> Option<u32> {
        match self.role {
            Role::Host => {
                let now = self.started.elapsed().as_secs_f64();
                let trip = &self.traffic.host.get(&id)?.trip;
                trip.ping(now).map(|s| (s * 1000.0).round() as u32)
            }
            Role::Client => self.pings.told.get(&id).copied(),
        }
    }

    /// Host: who is above `limit` for too long is sent away (`None`: nobody).
    pub fn set_ping_limit(&mut self, limit: Option<PingLimit>) {
        self.pings.limit = limit;
    }

    /// Host: mods go to or come from these addresses now, which fills the line there.
    pub fn set_busy(&mut self, busy: Vec<std::net::IpAddr>) {
        self.pings.busy = busy;
    }

    /// The way to the host as the host tells it, for `ways` (client).
    pub(super) fn way_to_host(&self) -> Option<(std::net::IpAddr, Option<f64>)> {
        let ip = self.host?.ip().to_canonical();
        let (at, extra) = self.pings.way?;
        (at.elapsed().as_secs_f32() < HOLDS).then_some((ip, extra))
    }

    /// The host's step of a frame: tell the pings, and judge them.
    pub(super) fn tick_pings(&mut self, dt: f32) {
        self.pings.acc += dt;
        if self.role != Role::Host || self.pings.acc < EVERY {
            return;
        }
        self.pings.acc = 0.0;
        self.pings.turns = self.pings.turns.wrapping_add(1);
        let now = self.started.elapsed().as_secs_f64();
        let all: Vec<_> = self
            .peers
            .iter()
            .filter_map(|(id, p)| {
                let at = p.addr?;
                crate::ws::player_joined(at);
                // (mods through the relay come from 127.0.0.1: any of its players' then)
                let ips = [at.ip().to_canonical(), crate::ws::source_of(at)];
                let busy = ips.iter().any(|ip| self.pings.busy.contains(ip));
                Some((*id, self.ping(*id), busy))
            })
            .collect();
        let list: String = if self.pings.turns % LIST_EVERY == 0 {
            let known = all.iter().filter_map(|(id, p, _)| Some((id, (*p)?)));
            known.map(|(id, p)| format!("{id}:{p};")).collect()
        } else {
            String::new()
        };
        for (id, ..) in &all {
            let trip = self.traffic.host.get_mut(id).map(|s| &mut s.trip);
            let Some(trip) = trip.filter(|t| t.known(now)) else {
                continue;
            };
            let way = match trip.extra(now) {
                Some(s) => format!("{:.0}", s * 1000.0),
                None => "-".into(),
            };
            if let Some(to) = self.peer_addr(*id) {
                self.send(format!("PING|{way}|{list}").as_bytes(), to);
            }
        }
        for v in self.pings.judge(now, &all) {
            let limit = self.pings.limit.map_or(0, |l| l.ms);
            match v {
                Verdict::Warn(id, ping) => {
                    log::info!(
                        "LAN: player {id} answers after {ping} ms, more than the {limit} ms allowed: warned"
                    );
                    if let Some(to) = self.peer_addr(id) {
                        let text = format!(
                            "NOTE|your connection to this server is slow (ping {ping} ms, at most {limit}): if it stays so, you are sent away"
                        );
                        self.send(text.as_bytes(), to);
                    }
                }
                Verdict::SendAway(id, ping) => {
                    log::warn!(
                        "LAN: player {id} answered after {ping} ms for too long, more than the {limit} ms allowed: sent away"
                    );
                    let why = format!(
                        "your connection to this server is too slow (ping {ping} ms, at most {limit})"
                    );
                    self.kick(id, &why, false);
                }
            }
        }
    }

    /// `PING|<ms longer than at best, or ->|<player>:<ms>;...` (client; the list only now
    /// and then).
    pub(super) fn on_pings(&mut self, way: &str, list: &str) {
        let extra = way.parse::<u32>().ok().map(|ms| f64::from(ms) / 1000.0);
        self.pings.way = Some((Instant::now(), extra));
        if !list.is_empty() {
            let one = |p: &str| {
                let (id, ms) = p.split_once(':')?;
                Some((id.parse().ok()?, ms.parse().ok()?))
            };
            self.pings.told = list.split(';').filter_map(one).take(256).collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pings(ms: u32, after: u32) -> Pings {
        Pings {
            limit: Some(PingLimit { ms, after }),
            ..Default::default()
        }
    }

    #[test]
    fn who_stays_above_the_limit_is_warned_and_then_sent_away() {
        let mut p = pings(400, 20);
        let all = [(2, Some(900), false), (3, Some(60), false)];
        for s in 0..10 {
            assert_eq!(p.judge(f64::from(s), &all), []);
        }
        assert_eq!(p.judge(10.0, &all), [Verdict::Warn(2, 900)]);
        assert_eq!(p.judge(19.9, &all), []);
        assert_eq!(p.judge(20.0, &all), [Verdict::SendAway(2, 900)]);
    }

    #[test]
    fn a_player_behind_the_gateway_goes_by_their_own_address() {
        let at = SocketAddr::from(([127, 0, 0, 1], 9));
        let own = std::net::IpAddr::from([192, 0, 2, 7]);
        let known = crate::ws::GatewayClient::register(at, own);
        assert_eq!(crate::ws::source_of(at), own);
        drop(known);
        assert_eq!(crate::ws::source_of(at), at.ip());
    }

    #[test]
    fn the_gateway_learns_which_of_its_sockets_are_players() {
        let mut host = LanSession::host(0, "host", WorldInfo::default(), true).unwrap();
        let port = host.local_addr().unwrap().port();
        let mut c = LanSession::join(
            &format!("127.0.0.1:{port}"),
            "c",
            WorldInfo::default(),
            Duration::from_millis(10),
        )
        .unwrap();
        let at = SocketAddr::from(([127, 0, 0, 1], c.local_addr().unwrap().port()));
        let known = crate::ws::GatewayClient::register(at, [192, 0, 2, 8].into());
        let nobody = SocketAddr::from(([127, 0, 0, 1], 8));
        let other = crate::ws::GatewayClient::register(nobody, [192, 0, 2, 8].into());
        let t0 = Instant::now();
        while !known.has_joined() && t0.elapsed() < Duration::from_secs(10) {
            c.tick(0.05, &Pose::default());
            host.tick(0.05, &Pose::default());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(known.has_joined() && !other.has_joined());
    }

    #[test]
    fn a_moment_below_the_limit_starts_the_count_anew() {
        let mut p = pings(400, 20);
        for s in 0..200 {
            let ping = if s % 15 == 0 { 300 } else { 900 };
            let said = p.judge(
                f64::from(s),
                &[(2, Some(ping), false), (3, Some(60), false)],
            );
            assert!(!said.iter().any(|v| matches!(v, Verdict::SendAway(..))));
        }
    }

    #[test]
    fn nobody_goes_for_the_servers_own_line_or_for_the_mods() {
        for all in [
            // everybody is slow: the server's line
            vec![(2, Some(900), false), (3, Some(700), false)],
            // alone
            vec![(2, Some(900), false)],
            // mods on their way there
            vec![(2, Some(900), true), (3, Some(60), false)],
            // nothing known
            vec![(2, None, false), (3, Some(60), false)],
        ] {
            let mut p = pings(400, 5);
            for s in 0..60 {
                assert_eq!(p.judge(f64::from(s), &all), [], "{all:?}");
            }
        }
        let mut off = Pings::default();
        let all = [(2, Some(9000), false), (3, Some(60), false)];
        assert!((0..60).all(|s| off.judge(f64::from(s), &all).is_empty()));
    }
}
