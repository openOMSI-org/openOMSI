//! Who goes on with a room when its host leaves. Every game that agrees keeps a place to host
//! from ready and tells the host its code; the host tells all of them the order. Once the host is
//! gone the first in line opens a new session on its place and the others join it there.
//!
//! The words are session commands, so a game that does not know them only ignores them.

use crate::handover::PreparedJoin;
use omsi_net::BanMark;
use omsi_net::host_ports::HostSeat;
use omsi_net::{LanSession, Pose, Role, SessionCode, WorldInfo, is_parked};
use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

const HEIRS_MAX: usize = 4;
const BANS_MAX: usize = 32;
/// A computer's score, the best there is: among equals the one who came first is first in line.
const SCORE_MAX: u8 = 2;
/// Each command is one datagram that may be lost: everything is said again this often.
const SAY_EVERY: f32 = 5.0;
/// How long the others look for one heir.
const LOOK_FOR: Duration = Duration::from_secs(45);
/// The same when the relay knows it as a host, and once a search when the relay is silent: its tunnel may need a second or third start.
const LOOK_FOR_SEEN: Duration = Duration::from_secs(180);
const TRY_AGAIN: Duration = Duration::from_secs(1);
/// After `LOOK_FOR`: each try asks the relay, which counts.
const TRY_AGAIN_LATE: Duration = Duration::from_secs(10);

/// What the host simulates, for the heir to go on with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Population {
    pub traffic: usize,
    pub timetable: bool,
    pub passengers: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heir {
    pub id: u32,
    pub code: String,
}

#[derive(Default)]
pub struct Heirs {
    seat: Option<HostSeat>,
    /// The host's: what each player offered, by their number.
    offers: BTreeMap<u32, (u8, String)>,
    /// A client's: the order as far as it was heard.
    order: Vec<Option<Heir>>,
    population: Option<Population>,
    tour_seed: Option<u64>,
    /// As the host last said them, and the time before: one may be on its way.
    bans: [Vec<BanMark>; 2],
    said: f32,
}

impl Heirs {
    /// Once a frame; `willing` is whether this game would host the room.
    pub fn tick(&mut self, lan: &mut LanSession, dt: f32, population: Population, willing: bool) {
        self.tick_host(lan, dt, population);
        if !willing {
            self.withdraw(lan);
        }
    }

    fn tick_host(&mut self, lan: &mut LanSession, dt: f32, population: Population) {
        if lan.role != Role::Host {
            return;
        }
        self.said += dt;
        if self.said < SAY_EVERY {
            return;
        }
        self.said = 0.0;
        let players: Vec<u32> = lan
            .peers()
            .filter(|p| p.has_info && !is_parked(p.pose.id))
            .map(|p| p.pose.id)
            .collect();
        self.offers.retain(|id, _| players.contains(id));
        let order = self.ranked();
        let (seed, bans) = (crate::game::tour_seed(lan), lan.ban_marks());
        let newest = bans.len().saturating_sub(BANS_MAX);
        for id in players {
            if !self.offers.contains_key(&id) {
                lan.command(id, "heir?");
            }
            for (rank, heir) in order.iter().enumerate() {
                let count = order.len();
                lan.command(
                    id,
                    &format!("heir {rank} {count} {} {}", heir.id, heir.code),
                );
            }
            lan.command(
                id,
                &format!(
                    "heir-world {} {} {} {} {seed:x}",
                    population.traffic,
                    u8::from(population.timetable),
                    u8::from(population.passengers),
                    order.len()
                ),
            );
            if order.iter().any(|h| h.id == id) {
                for b in &bans[newest..] {
                    lan.command(id, &format!("heir-ban {:x} {:x}", b.salt, b.mark));
                }
            }
        }
    }

    fn ranked(&self) -> Vec<Heir> {
        let mut all: Vec<_> = self.offers.iter().collect();
        all.sort_by_key(|(id, (score, _))| (std::cmp::Reverse(*score), **id));
        all.into_iter()
            .take(HEIRS_MAX)
            .map(|(id, (_, code))| Heir {
                id: *id,
                code: code.clone(),
            })
            .collect()
    }

    /// A command that is ours; `score` is how fit this game is to host, none when it will not.
    pub fn on_command(
        &mut self,
        lan: &mut LanSession,
        from: u32,
        text: &str,
        score: Option<u8>,
    ) -> bool {
        let mut words = text.split(' ');
        let word = words.next().unwrap_or_default();
        if !matches!(
            word,
            "heir?" | "heir-offer" | "heir-no" | "heir" | "heir-world" | "heir-ban"
        ) {
            return false;
        }
        match (word, lan.role) {
            ("heir-offer", Role::Host) => {
                let score = words.next().and_then(|w| w.parse().ok());
                let code = words.next().filter(|c| self.is_own_place(lan, from, c));
                if let (Some(score), Some(code)) = (score, code) {
                    let score = SCORE_MAX.min(score);
                    self.offers.insert(from, (score, code.to_string()));
                }
            }
            ("heir-no", Role::Host) => {
                self.offers.remove(&from);
            }
            ("heir?", Role::Client) if from == 1 => {
                if let Some(score) = score {
                    self.offer(lan, score);
                }
            }
            ("heir", Role::Client) if from == 1 => {
                self.hear(words);
                let named = self.order.iter().flatten().any(|h| h.id == lan.my_id);
                if named && self.seat.is_none() {
                    lan.command(1, "heir-no");
                }
            }
            ("heir-world", Role::Client) if from == 1 => {
                let mut number = || words.next().and_then(|w| w.parse::<usize>().ok());
                if let (Some(traffic), Some(timetable), Some(passengers), Some(heirs)) =
                    (number(), number(), number(), number())
                {
                    self.order.truncate(heirs);
                    self.population = Some(Population {
                        traffic: traffic.min(1000),
                        timetable: timetable == 1,
                        passengers: passengers == 1,
                    });
                    self.tour_seed = words.next().and_then(|w| u64::from_str_radix(w, 16).ok());
                    self.bans[1] = std::mem::take(&mut self.bans[0]);
                }
            }
            ("heir-ban", Role::Client) if from == 1 => {
                let salt = words.next().and_then(|w| u64::from_str_radix(w, 16).ok());
                let mark = words.next().and_then(|w| u32::from_str_radix(w, 16).ok());
                if let (Some(salt), Some(mark)) = (salt, mark) {
                    let ban = BanMark { salt, mark };
                    if self.bans[0].len() < BANS_MAX && !self.bans[0].contains(&ban) {
                        self.bans[0].push(ban);
                    }
                }
            }
            _ => {}
        }
        true
    }

    /// Is `code` a place to join that is neither this room nor what another player offered?
    fn is_own_place(&self, lan: &LanSession, from: u32, code: &str) -> bool {
        let session = |c: &str| SessionCode::decode(c).ok().map(|c| c.session);
        let mut others = self.offers.iter().filter(|(id, _)| **id != from);
        joinable(code)
            && session(code) != Some(lan.session)
            && others.all(|(_, (_, other))| session(other) != session(code))
    }

    fn offer(&mut self, lan: &mut LanSession, score: u8) {
        if self.seat.is_none() {
            match HostSeat::reserve() {
                Ok(seat) => self.seat = Some(seat),
                Err(e) => return log::warn!("LAN: no place to host from: {e}"),
            }
        }
        if let Some(code) = self.seat.as_ref().and_then(HostSeat::code) {
            lan.command(1, &format!("heir-offer {score} {}", code.encode()));
        }
    }

    /// This game will not host any more.
    fn withdraw(&mut self, lan: &mut LanSession) {
        if lan.role == Role::Client && self.seat.take().is_some() {
            lan.command(1, "heir-no");
        }
    }

    fn hear<'a>(&mut self, mut words: impl Iterator<Item = &'a str>) -> Option<()> {
        let rank: usize = words.next()?.parse().ok()?;
        let count: usize = words.next()?.parse().ok()?;
        let id: u32 = words.next()?.parse().ok()?;
        let code = words.next().filter(|c| joinable(c))?.to_string();
        if count > HEIRS_MAX || rank >= count {
            return None;
        }
        self.order.resize(count, None);
        self.order[rank] = Some(Heir { id, code });
        Some(())
    }

    /// The order a client heard, up to the first gap.
    pub fn order(&self) -> Vec<Heir> {
        self.order.iter().map_while(Clone::clone).collect()
    }

    /// What the host simulated, once it has said so.
    pub fn population(&self) -> Option<Population> {
        self.population
    }

    /// Whether another player looks for the room at this game's place since the last call.
    pub fn knocked(&self) -> bool {
        self.seat.as_ref().is_some_and(HostSeat::knocked)
    }

    /// What the old host's room had and the new one keeps.
    pub fn hand_on(&self, lan: &mut LanSession) {
        lan.tour_seed = self.tour_seed;
        lan.inherit_bans(&self.banned());
    }

    fn banned(&self) -> Vec<BanMark> {
        let [now, before] = &self.bans;
        let mut all = now.clone();
        all.extend(before.iter().filter(|b| !now.contains(b)));
        all
    }

    /// The place kept ready, or a new one for a game that never was in line.
    pub fn take_seat(&mut self) -> Option<HostSeat> {
        self.seat.take().or_else(|| HostSeat::reserve().ok())
    }
}

/// What a game without its host does now.
pub enum Step {
    Wait,
    /// It is this game's turn to host.
    Host,
    Join(Box<PreparedJoin>),
}

/// A client's way to the next host, along the order it heard.
pub struct Search {
    order: Vec<Heir>,
    me: u32,
    at: usize,
    hosted: bool,
    /// Whether the relay knows this heir as a host; none when it did not answer.
    seen: Option<bool>,
    began: Instant,
    since: Instant,
    tried: Option<Instant>,
    trying: Option<Receiver<Result<PreparedJoin, (String, Option<bool>)>>>,
}

impl Search {
    pub fn new(order: Vec<Heir>, me: u32) -> Search {
        log::info!("LAN: the host is missed; {} in line", order.len());
        Search {
            order,
            me,
            at: 0,
            hosted: false,
            seen: Some(false),
            began: Instant::now(),
            since: Instant::now(),
            tried: None,
            trying: None,
        }
    }

    /// Whether somebody else's turn to host is waited for.
    pub fn waits(&self) -> bool {
        self.order.get(self.at).is_some_and(|h| h.id != self.me)
    }

    fn next(&mut self) {
        self.at += 1;
        self.seen = Some(false);
        self.since = Instant::now();
        self.tried = None;
        self.trying = None;
    }

    /// Once a frame; `busy` while another room is being joined, `gone` once it is sure that the
    /// host is. `player` is asked for each try.
    pub fn tick(
        &mut self,
        busy: bool,
        gone: bool,
        player: impl FnOnce() -> (String, WorldInfo, Pose),
    ) -> Step {
        if !gone {
            self.since = Instant::now();
            self.began = self.since;
        }
        // (whoever is not in line, or heard of none, goes on by itself in the end)
        let Some(heir) = self.order.get(self.at).filter(|h| h.id != self.me) else {
            if !gone {
                return Step::Wait;
            }
            self.at = self.order.len();
            return match std::mem::replace(&mut self.hosted, true) {
                false => Step::Host,
                true => Step::Wait,
            };
        };
        if let Some(rx) = self.trying.take() {
            match rx.try_recv() {
                Ok(Ok(room)) => {
                    log::info!("LAN: found the next host of the room");
                    return Step::Join(Box::new(room));
                }
                Ok(Err((why, seen))) => {
                    self.seen = seen;
                    log::info!("LAN: the next host does not answer yet: {why}");
                }
                Err(TryRecvError::Empty) => self.trying = Some(rx),
                Err(TryRecvError::Disconnected) => {}
            }
            return Step::Wait;
        }
        let patience = match self.seen {
            Some(true) => LOOK_FOR_SEEN,
            None if self.began.elapsed() < LOOK_FOR_SEEN => LOOK_FOR_SEEN,
            _ => LOOK_FOR,
        };
        let pause = match self.since.elapsed() > LOOK_FOR {
            true => TRY_AGAIN_LATE,
            false => TRY_AGAIN,
        };
        if self.since.elapsed() > patience {
            log::info!("LAN: the next host never came; on to the one after");
            self.next();
        } else if !busy && self.tried.is_none_or(|t| t.elapsed() >= pause) {
            self.tried = Some(Instant::now());
            let (code, seen) = (heir.code.clone(), self.seen);
            let (name, world, planned) = player();
            self.trying = on_thread("room-heir", move || {
                PreparedJoin::connect(&code, &name, world, &planned).map_err(|why| {
                    (
                        why,
                        seen.filter(|s| *s)
                            .or_else(|| omsi_net::bridge::is_hosted(&code)),
                    )
                })
            });
        }
        Step::Wait
    }
}

/// What `work` gives, once it is done; none when no thread can be started for it.
pub fn on_thread<T: Send + 'static>(
    name: &str,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<Receiver<T>> {
    let (tx, rx) = channel();
    let started = std::thread::Builder::new()
        .name(name.into())
        .spawn(move || drop(tx.send(work())));
    match started {
        Ok(_) => Some(rx),
        Err(e) => {
            log::warn!("LAN: {name} did not start: {e}");
            None
        }
    }
}

fn joinable(code: &str) -> bool {
    SessionCode::decode(code).is_ok_and(|c| u32::from(c.protocol) == omsi_net::PROTOCOL)
}

#[cfg(test)]
mod tests {
    use super::*;
    use omsi_net::{Pose, WorldInfo};
    use std::time::Instant;

    fn driver() -> Pose {
        Pose {
            bus: "Vehicles/Test/test.bus".into(),
            ..Default::default()
        }
    }

    struct Game {
        lan: LanSession,
        heirs: Heirs,
        score: Option<u8>,
    }

    impl Game {
        fn new(lan: LanSession, score: Option<u8>) -> Game {
            Game {
                lan,
                heirs: Heirs::default(),
                score,
            }
        }

        fn joining(code: &SessionCode, name: &str, score: Option<u8>) -> Game {
            let at = std::net::SocketAddr::from(([127, 0, 0, 1], code.port));
            let lan =
                LanSession::join_addr(vec![at], Some(code.session), name, WorldInfo::default());
            Game::new(lan.unwrap(), score)
        }

        fn step(&mut self) {
            self.lan.tick(0.05, &driver());
            for (from, text) in self.lan.take_commands() {
                self.heirs
                    .on_command(&mut self.lan, from, &text, self.score);
            }
            let world = Population {
                traffic: 40,
                timetable: true,
                passengers: true,
            };
            self.heirs.tick_host(&mut self.lan, 0.5, world);
        }
    }

    fn until(games: &mut [&mut Game], what: &str, done: impl Fn(&[&mut Game]) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !done(games) {
            assert!(Instant::now() < end, "never came: {what}");
            games.iter_mut().for_each(|g| g.step());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_ban_that_was_lifted_does_not_stay_with_the_heirs() {
        let at = std::net::SocketAddr::from(([127, 0, 0, 1], 9));
        let mut lan =
            LanSession::join_addr(vec![at], Some(1), "heir", WorldInfo::default()).unwrap();
        let mut heirs = Heirs::default();
        let mut hear = |words: &[&str]| {
            for w in words {
                assert!(heirs.on_command(&mut lan, 1, w, Some(2)));
            }
            heirs.banned().iter().map(|b| b.mark).collect::<Vec<_>>()
        };
        let world = "heir-world 0 0 0 1 0";
        assert_eq!(hear(&[world, "heir-ban 1 a", "heir-ban 1 b"]), [0xa, 0xb]);
        assert_eq!(hear(&[world, "heir-ban 1 b"]), [0xb, 0xa], "once more");
        assert_eq!(hear(&[world, "heir-ban 1 b"]), [0xb]);
    }

    #[test]
    fn a_game_hosts_when_its_turn_comes_and_finds_the_heir_before_it() {
        let player = || ("Ann".to_string(), WorldInfo::default(), driver());
        let host = LanSession::host(0, "heir", WorldInfo::default(), true).unwrap();
        let heir = |id, code: &SessionCode| Heir {
            id,
            code: code.encode(),
        };
        let code = host.code().unwrap();
        let mut last = Search::new(vec![heir(2, &code), heir(3, &code)], 3);
        assert!(matches!(last.tick(true, true, player), Step::Wait));
        assert!(last.trying.is_none(), "busy with another room");
        last.since = Instant::now().checked_sub(LOOK_FOR * 2).unwrap();
        assert!(matches!(last.tick(false, true, player), Step::Wait));
        assert!(matches!(last.tick(false, true, player), Step::Host));
        assert!(
            matches!(last.tick(false, true, player), Step::Wait),
            "nobody left"
        );
    }

    #[test]
    fn a_silent_host_is_replaced_once_somebody_else_misses_it_too() {
        let player = || ("Ann".to_string(), WorldInfo::default(), driver());
        let mut heirs = Heirs::default();
        assert!(!heirs.knocked());
        heirs.seat = Some(HostSeat::reserve().unwrap());
        let mut code = heirs.seat.as_ref().and_then(HostSeat::code).unwrap();
        code.ips = vec![std::net::Ipv4Addr::LOCALHOST];
        let line = vec![Heir {
            id: 2,
            code: code.encode(),
        }];
        let mut heir = Search::new(line.clone(), 2);
        assert!(matches!(
            heir.tick(false, heirs.knocked(), player),
            Step::Wait
        ));
        let to = (std::net::Ipv4Addr::LOCALHOST, code.port);
        let stranger = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        for _ in 0..100 {
            stranger.send_to(b"HELLO|0|KEYS|", to).unwrap();
        }
        std::thread::sleep(Duration::from_millis(50));
        assert!(!heirs.knocked(), "not a game of ours");
        let ask = format!("HELLO|{}|KEYS|00|", omsi_net::PROTOCOL);
        for _ in 0..100 {
            stranger.send_to(ask.as_bytes(), to).unwrap();
        }
        std::thread::sleep(Duration::from_millis(50));
        assert!(heirs.knocked());
        assert!(!heirs.knocked(), "nothing old is left");
        let mut other = Search::new(line, 3);
        assert!(matches!(other.tick(false, false, player), Step::Wait));
        let end = Instant::now() + Duration::from_secs(10);
        while !heirs.knocked() {
            assert!(Instant::now() < end, "nobody knocked");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(matches!(heir.tick(false, true, player), Step::Host));
    }

    #[test]
    fn a_game_that_is_not_in_line_goes_on_by_itself_in_the_end() {
        let player = || ("Eve".to_string(), WorldInfo::default(), driver());
        let mut early = Search::new(vec![], 7);
        assert!(matches!(early.tick(false, true, player), Step::Host));
        assert!(matches!(early.tick(false, true, player), Step::Wait));
        let host = LanSession::host(0, "heir", WorldInfo::default(), true).unwrap();
        let code = host.code().unwrap().encode();
        let mut fifth = Search::new(vec![Heir { id: 2, code }], 7);
        assert!(matches!(fifth.tick(true, true, player), Step::Wait));
        fifth.since = Instant::now().checked_sub(LOOK_FOR * 2).unwrap();
        assert!(matches!(fifth.tick(true, true, player), Step::Wait));
        assert!(matches!(fifth.tick(true, true, player), Step::Host));
    }

    #[test]
    fn an_heir_the_relay_knows_is_looked_for_until_its_tunnel_is_there() {
        let player = || ("Eve".to_string(), WorldInfo::default(), driver());
        let host = LanSession::host(0, "heir", WorldInfo::default(), true).unwrap();
        let code = host.code().unwrap().encode();
        let line = [2, 3].map(|id| Heir {
            id,
            code: code.clone(),
        });
        let mut third = Search::new(line.to_vec(), 7);
        let (tx, rx) = channel();
        third.trying = Some(rx);
        tx.send(Err(("silent".into(), Some(true)))).unwrap();
        third.tick(true, true, player);
        third.since = Instant::now().checked_sub(LOOK_FOR * 2).unwrap();
        third.tick(true, true, player);
        assert_eq!(third.at, 0);
        third.since = Instant::now().checked_sub(LOOK_FOR_SEEN * 2).unwrap();
        third.tick(true, true, player);
        assert_eq!((third.at, third.seen), (1, Some(false)));
        third.seen = None;
        third.since = Instant::now().checked_sub(LOOK_FOR * 2).unwrap();
        third.tick(true, true, player);
        assert_eq!(third.at, 1, "a silent relay is given time");
        third.began = third.since.checked_sub(LOOK_FOR_SEEN).unwrap();
        third.tick(true, true, player);
        assert_eq!(third.at, 2, "once");
    }

    #[test]
    fn the_others_meet_again_at_the_first_heir_when_the_host_leaves() {
        let host = LanSession::host(0, "host", WorldInfo::default(), true).unwrap();
        let code = host.code().unwrap();
        let mut host = Game::new(host, None);
        let mut phone = Game::joining(&code, "phone", Some(1));
        let mut computer = Game::joining(&code, "computer", Some(2));
        until(
            &mut [&mut host, &mut phone, &mut computer],
            "both know the order",
            |g| g[1..].iter().all(|g| g.heirs.order().len() == 2),
        );
        let order = computer.heirs.order();
        assert_eq!(order, phone.heirs.order());
        assert_eq!(order[0].id, computer.lan.my_id, "a computer before a phone");
        assert_eq!(computer.heirs.population().unwrap().traffic, 40);

        let seed = crate::game::tour_seed(&host.lan);
        drop(host);
        until(
            &mut [&mut phone, &mut computer],
            "the host is missed",
            |g| g.iter().all(|g| g.lan.host_lost()),
        );
        let seat = computer.heirs.take_seat().unwrap();
        let mut next = LanSession::host_on(seat, "computer", WorldInfo::default());
        computer.heirs.hand_on(&mut next);
        assert_eq!(
            crate::game::tour_seed(&next),
            seed,
            "each tour keeps its bus"
        );
        let code = SessionCode::decode(&order[0].code).unwrap();
        assert_eq!(next.session, code.session);
        let mut next = Game::new(next, None);
        let mut follower = Game::joining(&code, "phone", Some(1));
        until(&mut [&mut next, &mut follower], "they meet again", |g| {
            g[1].lan.connected && g[0].lan.peer_count() == 1
        });
    }

    #[test]
    fn a_game_that_will_not_host_is_not_in_line() {
        let host = LanSession::host(0, "host", WorldInfo::default(), true).unwrap();
        let code = host.code().unwrap();
        let mut host = Game::new(host, None);
        let mut willing = Game::joining(&code, "willing", Some(2));
        let mut other = Game::joining(&code, "other", None);
        until(
            &mut [&mut host, &mut willing, &mut other],
            "the order is known",
            |g| g[1..].iter().all(|g| !g.heirs.order().is_empty()),
        );
        assert_eq!(other.heirs.order().len(), 1);
        assert_eq!(other.heirs.order()[0].id, willing.lan.my_id);
        assert!(other.heirs.seat.is_none());
    }

    #[test]
    fn a_game_that_withdraws_leaves_the_line_for_everybody() {
        let host = LanSession::host(0, "host", WorldInfo::default(), true).unwrap();
        let code = host.code().unwrap();
        let mut host = Game::new(host, None);
        let mut heir = Game::joining(&code, "heir", Some(2));
        let mut other = Game::joining(&code, "other", None);
        until(
            &mut [&mut host, &mut heir, &mut other],
            "the order is known",
            |g| g[1..].iter().all(|g| g.heirs.order().len() == 1),
        );
        heir.score = None;
        // (as if the word was lost: the host names it again and is told again)
        heir.heirs.seat = None;
        until(
            &mut [&mut host, &mut heir, &mut other],
            "nobody is in line",
            |g| g[1..].iter().all(|g| g.heirs.order().is_empty()),
        );
    }

    #[test]
    fn each_player_offers_one_place_of_its_own() {
        let mut host = LanSession::host(0, "host", WorldInfo::default(), true).unwrap();
        let room = host.code().unwrap();
        let place = |session| SessionCode {
            session,
            ..room.clone()
        };
        let (one, other) = (place(0xa1), place(0xa2));
        let mut heirs = Heirs::default();
        let mut offer = |from, score: u8, code: &SessionCode| {
            let line = format!("heir-offer {score} {}", code.encode());
            heirs.on_command(&mut host, from, &line, None);
            heirs.ranked().iter().map(|h| h.id).collect::<Vec<_>>()
        };
        assert_eq!(offer(5, 2, &one), [5]);
        assert_eq!(offer(4, 1, &other), [5, 4], "a computer before a phone");
        assert_eq!(offer(6, 255, &place(0xa3)), [5, 6, 4], "no better than one");
        // the room itself, or a place somebody else keeps, is none of this player's
        assert_eq!(offer(7, 2, &room), [5, 6, 4]);
        assert_eq!(offer(7, 2, &one), [5, 6, 4]);
        // said again, or another of its own
        assert_eq!(offer(5, 2, &one), [5, 6, 4]);
        assert_eq!(offer(5, 2, &place(0xa4)), [5, 6, 4]);
    }

    #[test]
    fn only_the_host_says_the_order() {
        let host = LanSession::host(0, "host", WorldInfo::default(), true).unwrap();
        let code = host.code().unwrap();
        let mut game = Game::joining(&code, "client", Some(2));
        let line = format!("heir 0 1 3 {}", code.encode());
        assert!(game.heirs.on_command(&mut game.lan, 3, &line, Some(2)));
        assert!(game.heirs.order().is_empty());
        assert!(
            game.heirs
                .on_command(&mut game.lan, 1, "heir 7 9 3 x", Some(2))
        );
        assert!(game.heirs.order().is_empty());
        assert!(
            !game
                .heirs
                .on_command(&mut game.lan, 1, "tp-policy 1", Some(2))
        );
    }
}
