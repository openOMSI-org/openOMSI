//! A session of a company (`--company <id>`): the host lets only the company's members stay,
//! gives each the bus and the line the owner chose for them, and a member's game proves who
//! it is when the host asks. What is said and checked is `omsi_company::gate`; this module
//! is the game's part: the file with the companies, the players, the kick and the duty.
//!
//! Without `--company` nothing here does anything: a session is what it always was.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use omsi_company::gate::{Gate, Outcome, Pass};
use omsi_company::keys::Key;

use crate::App;

/// How long a player has, after their bus is known, to show they are a member.
const GRACE: Duration = Duration::from_secs(20);
/// How long a player may stay without having sent who they are at all (every openOMSI game
/// says it every two seconds from the moment it joins), before they are sent away: a program
/// that never says it, or a connection that stopped, was never counted against `GRACE`.
const NO_INFO_GRACE: Duration = Duration::from_secs(60);
/// How often the host reads the companies' file again (the owner may have changed it).
const RELOAD: Duration = Duration::from_secs(10);
/// How often the door looks at who is in the session. The lobby changes by the second, not by
/// the frame (a member has `GRACE` to show who they are), and the look builds a list of the
/// peers, so it is not made every gameplay tick.
const LOOK: Duration = Duration::from_millis(250);

/// The session's company, as the host's door or as a member's pass.
#[derive(Default)]
pub(crate) struct CompanyNet {
    host: Option<Door>,
    pass: Option<Member>,
    /// Whether `--company` was read (once).
    started: bool,
}

struct Door {
    gate: Gate,
    since: Instant,
    reloaded: Instant,
    /// The last look at the peers (`LOOK`).
    looked: Instant,
    /// The companies' file being read again off the game thread; its answer comes here.
    reading: Option<std::sync::mpsc::Receiver<Option<omsi_company::Company>>>,
    /// When each player's bus became known and they were not yet members.
    waiting: HashMap<u32, Instant>,
    /// When each player not yet admitted was first seen without having said who they are.
    unheard: HashMap<u32, Instant>,
    /// The last line/tour assignment sent to each player, so a live edit is sent again.
    duty_assignments: HashMap<u32, Option<DutyAssignment>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DutyAssignment {
    line: String,
    tour: String,
}

/// Remember each player's last assignment and report whether the host should send an update.
fn record_duty_assignment(
    sent: &mut HashMap<u32, Option<DutyAssignment>>,
    peer: u32,
    next: Option<DutyAssignment>,
) -> bool {
    if sent.get(&peer) == Some(&next) {
        false
    } else {
        sent.insert(peer, next);
        true
    }
}

/// Starts `id`'s wait when it has none, and says whether it has lasted past `limit` (the wait
/// ends then: the player is being sent away).
fn overdue(waits: &mut HashMap<u32, Instant>, id: u32, limit: Duration) -> bool {
    overdue_at(waits, id, limit, Instant::now())
}

fn overdue_at(waits: &mut HashMap<u32, Instant>, id: u32, limit: Duration, now: Instant) -> bool {
    let since = *waits.entry(id).or_insert(now);
    if now.saturating_duration_since(since) > limit {
        waits.remove(&id);
        true
    } else {
        false
    }
}

struct Member {
    company: String,
    key: Key,
    /// The player number we said `company-hi` as (we say it again when it changes).
    said_as: Option<u32>,
}

fn companies_path() -> Option<std::path::PathBuf> {
    omsi_cfg::folders::user_dir().map(|d| d.join("companies.json"))
}

fn load() -> Option<omsi_company::Store> {
    omsi_company::load_from(&companies_path()?)
        .map_err(|e| log::warn!("company: the companies could not be read: {e}"))
        .ok()
}

/// What the host saw of its members, to be written down (company id, visits).
type Visits = (String, Vec<(String, bool, u64)>);

/// Writes down what the host saw of its members (see `omsi_company::record_visits_in`). The
/// write takes the file's lock and goes to disk, so it is made by one thread of its own, in
/// the order the visits were seen; the game thread only hands them over.
fn record(company: &str, visits: &[(String, bool, u64)]) {
    static WRITER: std::sync::OnceLock<Option<std::sync::mpsc::Sender<Visits>>> =
        std::sync::OnceLock::new();
    if visits.is_empty() {
        return;
    }
    let writer = WRITER.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Visits>();
        std::thread::Builder::new()
            .name("company-visits".into())
            .spawn(move || {
                for (company, visits) in rx {
                    let Some(path) = companies_path() else {
                        continue;
                    };
                    if let Err(e) = omsi_company::record_visits_in(&path, &company, &visits) {
                        log::warn!("company: the visits could not be written down: {e}");
                    }
                }
            })
            .ok()
            .map(|_| tx)
    });
    if let Some(tx) = writer {
        let _ = tx.send((company.to_string(), visits.to_vec()));
    }
}

impl App {
    pub(crate) fn company_allows(&self, peer: u32) -> bool {
        self.net
            .company
            .host
            .as_ref()
            .is_some_and(|door| door.gate.admitted(peer).is_some())
    }
    /// Called once a frame while the session runs.
    pub(crate) fn company_tick(&mut self) {
        let Some(id) = self.args.company.clone() else {
            return;
        };
        let Some(role) = self.net.lan.as_ref().map(|l| l.role) else {
            self.net.company = CompanyNet::default();
            return;
        };
        if !self.net.company.started {
            if let Err(error) = self.company_start(&id, role) {
                log::error!("company: {error}");
                self.service_msg = Some((error, 10.0));
                self.net.company.started = true;
                self.net.lan = None;
                crate::lan::close_public_gateway();
                return;
            }
            self.net.company.started = true;
        }
        if role == omsi_net::Role::Host {
            self.company_door_tick();
        } else {
            self.company_pass_tick();
        }
    }

    fn company_start(&mut self, id: &str, role: omsi_net::Role) -> Result<(), String> {
        let store = load();
        match omsi_company::gate::start(store.as_ref(), id, role == omsi_net::Role::Host)? {
            omsi_company::gate::Start::Door(gate) => {
                log::info!(
                    "company: this session is for the members of {}",
                    gate.company().name
                );
                self.net.company.host = Some(Door {
                    gate,
                    since: Instant::now(),
                    reloaded: Instant::now(),
                    looked: Instant::now(),
                    reading: None,
                    waiting: HashMap::new(),
                    unheard: HashMap::new(),
                    duty_assignments: HashMap::new(),
                });
            }
            omsi_company::gate::Start::Pass(key) => {
                self.net.company.pass = Some(Member {
                    company: id.to_string(),
                    key,
                    said_as: None,
                });
            }
        }
        Ok(())
    }

    /// A member's game: say who we are when the host's number for us is known.
    fn company_pass_tick(&mut self) {
        let Some(lan) = self.net.lan.as_mut() else {
            return;
        };
        let me = lan.my_id;
        let Some(m) = self.net.company.pass.as_mut() else {
            return;
        };
        if me == 0 || m.said_as == Some(me) {
            return;
        }
        m.said_as = Some(me);
        let pass = Pass {
            company: &m.company,
            key: &m.key,
        };
        lan.command(1, &pass.hello());
    }

    /// The host's door: who is a member, who stays and what each is given.
    fn company_door_tick(&mut self) {
        let Some(door) = self.net.company.host.as_mut() else {
            return;
        };
        let Some(lan) = self.net.lan.as_mut() else {
            return;
        };
        // the owner may have changed the company: members taken out go, the others are given
        // what the company says now. The file is read on another thread (the game thread never
        // waits for the disk or for the launcher's lock); its answer is taken when it is there.
        if door.reading.is_none() && door.reloaded.elapsed() >= RELOAD {
            door.reloaded = Instant::now();
            let id = door.gate.company().id.clone();
            // (the time the members have been here, written down every few seconds)
            record(&id, &door.gate.stays());
            let (tx, rx) = std::sync::mpsc::channel();
            let spawned = std::thread::Builder::new()
                .name("company-reload".into())
                .spawn(move || {
                    let _ = tx.send(load().and_then(|s| s.get(&id).cloned()));
                });
            if spawned.is_ok() {
                door.reading = Some(rx);
            }
        }
        let read = door.reading.as_ref().map(|rx| rx.try_recv());
        match read {
            Some(Ok(answer)) => {
                door.reading = None;
                if let Some(c) = answer {
                    for gone in door.gate.update(c) {
                        let name = door.gate.company().name.clone();
                        lan.kick(gone, &format!("you are no longer in {name}"), false);
                        door.duty_assignments.remove(&gone);
                    }
                }
            }
            // (the thread ended without an answer: asked again at the next reload)
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => door.reading = None,
            Some(Err(std::sync::mpsc::TryRecvError::Empty)) | None => {}
        }
        if door.looked.elapsed() < LOOK {
            return;
        }
        door.looked = Instant::now();
        let name = door.gate.company().name.clone();
        let peers: Vec<(u32, bool, String)> = lan
            .peers()
            .map(|p| (p.pose.id, p.has_info, p.pose.bus.clone()))
            .collect();
        let here: HashSet<u32> = peers.iter().map(|p| p.0).collect();
        door.waiting.retain(|id, _| here.contains(id));
        door.unheard.retain(|id, _| here.contains(id));
        door.duty_assignments.retain(|id, _| here.contains(id));
        record(&door.gate.company().id.clone(), &door.gate.sweep(&here));
        for (id, has_info, bus) in peers {
            if !has_info {
                // not heard from at all: a member is let be (their game says who they are
                // again), anybody else has `NO_INFO_GRACE` to do it
                if door.gate.admitted(id).is_none() && overdue(&mut door.unheard, id, NO_INFO_GRACE)
                {
                    lan.kick(
                        id,
                        &format!("this session is for the members of {name}"),
                        false,
                    );
                }
                continue;
            }
            door.unheard.remove(&id);
            let Some(a) = door.gate.admitted(id).cloned() else {
                // not a member (yet): a little time to show it, then away
                let since = *door.waiting.entry(id).or_insert_with(Instant::now);
                if since.elapsed() > GRACE {
                    door.waiting.remove(&id);
                    lan.kick(
                        id,
                        &format!("this session is for the members of {name}"),
                        false,
                    );
                }
                continue;
            };
            door.waiting.remove(&id);
            let given = door.gate.given(id);
            // the bus the owner gave this member (the owner and the members given none drive
            // what they like)
            if let Some(f) = given.and_then(|g| g.bus) {
                if !bus.is_empty()
                    && !omsi_lan::server_cfg::allows(std::slice::from_ref(&f.bus), &bus)
                {
                    let file = f.bus.rsplit('/').next().unwrap_or(&f.bus).to_string();
                    lan.kick(id, &format!("in {name} you drive {file}"), false);
                    continue;
                }
            }
            // Send the initial duty and any later change made by the owner while the
            // session is live. A per-player "sent once" marker misses changed assignments.
            let assignment = given.and_then(|g| g.line).map(|l| DutyAssignment {
                line: l.line.clone(),
                tour: l.tour.clone(),
            });
            if record_duty_assignment(&mut door.duty_assignments, id, assignment.clone()) {
                if let Some(l) = assignment.filter(|l| !l.tour.is_empty()) {
                    log::info!(
                        "company: {} is given line {} tour {}",
                        a.name,
                        l.line,
                        l.tour
                    );
                    lan.command(
                        id,
                        &format!("duty {}", omsi_lan::admin::duty_arg(&l.line, &l.tour, 0, 0)),
                    );
                }
            }
        }
    }

    /// A `company-…` command of player `from`.
    pub(crate) fn company_command(&mut self, from: u32, text: &str) {
        if self.args.company.is_some()
            && self
                .net
                .lan
                .as_ref()
                .is_some_and(|lan| lan.role == omsi_net::Role::Host)
            && self.net.company.host.is_none()
        {
            return;
        }
        // the host's door answers a player's words
        if let (Some(door), Some(lan)) = (self.net.company.host.as_mut(), self.net.lan.as_mut()) {
            let now = door.since.elapsed().as_secs();
            let out = door
                .gate
                .command(from, text, now, omsi_net::secure_random::<16>());
            match out {
                Outcome::Quiet => {}
                Outcome::Say(t) => lan.command(from, &t),
                Outcome::In(t, a) => {
                    log::info!("company: {} is in", a.name);
                    lan.command(from, &t);
                    record(&door.gate.company().id, &[(a.key.clone(), true, 0)]);
                    if let Some(text) = omsi_company::gate::welcome(door.gate.company(), &a.key) {
                        lan.command(from, &format!("notify welcome 12 info {text}"));
                    }
                }
            }
            return;
        }
        // the host's words to a member's game
        if from != 1 {
            return;
        }
        let me = self.net.lan.as_ref().map(|l| l.my_id).unwrap_or(0);
        if text.starts_with("company-ask ") {
            let answer = self.net.company.pass.as_ref().and_then(|m| {
                Pass {
                    company: &m.company,
                    key: &m.key,
                }
                .answer(text, me)
            });
            if let (Some(lines), Some(lan)) = (answer, self.net.lan.as_mut()) {
                for l in lines {
                    lan.command(1, &l);
                }
            }
        } else if let Some(name) = text.strip_prefix("company-ok") {
            log::info!("company: the host knows us as{name}");
        } else if let Some(why) = text.strip_prefix("company-no ") {
            log::warn!("company: the host did not take us: {why}");
            self.service_msg = Some((why.to_string(), 6.0));
        }
    }
}

#[cfg(test)]
mod duty_assignment_tests {
    use super::*;

    #[test]
    fn a_changed_line_or_tour_is_sent_again() {
        let mut sent = HashMap::new();
        let first = Some(DutyAssignment {
            line: "42".into(),
            tour: "A".into(),
        });
        assert!(record_duty_assignment(&mut sent, 7, first.clone()));
        assert!(!record_duty_assignment(&mut sent, 7, first));

        let changed_line = Some(DutyAssignment {
            line: "7".into(),
            tour: "A".into(),
        });
        assert!(record_duty_assignment(&mut sent, 7, changed_line.clone()));
        assert!(!record_duty_assignment(&mut sent, 7, changed_line));

        let changed_tour = Some(DutyAssignment {
            line: "7".into(),
            tour: "B".into(),
        });
        assert!(record_duty_assignment(&mut sent, 7, changed_tour));
    }

    #[test]
    fn removing_and_restoring_an_assignment_is_tracked() {
        let mut sent = HashMap::new();
        let assignment = Some(DutyAssignment {
            line: "42".into(),
            tour: "A".into(),
        });
        assert!(record_duty_assignment(&mut sent, 7, assignment.clone()));
        assert!(record_duty_assignment(&mut sent, 7, None));
        assert!(!record_duty_assignment(&mut sent, 7, None));
        assert!(record_duty_assignment(&mut sent, 7, assignment));
    }
}

#[cfg(test)]
mod door_cost_tests {
    use super::*;

    #[test]
    fn the_look_at_the_peers_is_rarer_than_a_frame_and_well_inside_the_grace() {
        assert!(LOOK >= Duration::from_millis(100));
        assert!(
            LOOK * 40 <= GRACE,
            "a member still has time to show who they are"
        );
        assert!(LOOK < RELOAD);
    }
}

#[cfg(test)]
mod no_info_tests {
    use super::*;

    #[test]
    fn a_player_who_never_says_who_they_are_is_sent_away_after_the_grace() {
        let t0 = Instant::now();
        let mut unheard = HashMap::new();
        // first seen: the wait starts, nobody is sent away
        assert!(!overdue_at(&mut unheard, 7, NO_INFO_GRACE, t0));
        // still inside the grace
        assert!(!overdue_at(
            &mut unheard,
            7,
            NO_INFO_GRACE,
            t0 + NO_INFO_GRACE
        ));
        // past it: sent away, and the wait is over
        let late = t0 + NO_INFO_GRACE + Duration::from_millis(1);
        assert!(overdue_at(&mut unheard, 7, NO_INFO_GRACE, late));
        assert!(!unheard.contains_key(&7));
    }

    #[test]
    fn each_player_has_a_wait_of_their_own() {
        let t0 = Instant::now();
        let mut unheard = HashMap::new();
        assert!(!overdue_at(&mut unheard, 1, NO_INFO_GRACE, t0));
        let later = t0 + NO_INFO_GRACE;
        assert!(!overdue_at(&mut unheard, 2, NO_INFO_GRACE, later));
        // the first is past its grace, the second only started
        let end = later + Duration::from_secs(1);
        assert!(overdue_at(&mut unheard, 1, NO_INFO_GRACE, end));
        assert!(!overdue_at(&mut unheard, 2, NO_INFO_GRACE, end));
    }

    #[test]
    fn the_grace_for_silence_is_longer_than_the_one_for_a_known_player() {
        // an openOMSI game says who it is every two seconds from the start: a minute of
        // silence is no game that is loading
        assert!(NO_INFO_GRACE > GRACE);
        assert!(NO_INFO_GRACE >= Duration::from_secs(30));
    }
}
