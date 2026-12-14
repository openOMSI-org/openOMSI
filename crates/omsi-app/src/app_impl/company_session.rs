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
/// How often the host reads the companies' file again (the owner may have changed it).
const RELOAD: Duration = Duration::from_secs(10);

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
    /// When each player's bus became known and they were not yet members.
    waiting: HashMap<u32, Instant>,
    /// The players whose duty was given.
    duty_given: HashSet<u32>,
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

/// Writes down what the host saw of its members (see `omsi_company::record_visits_in`).
fn record(company: &str, visits: &[(String, bool, u64)]) {
    let Some(path) = companies_path().filter(|_| !visits.is_empty()) else {
        return;
    };
    if let Err(e) = omsi_company::record_visits_in(&path, company, visits) {
        log::warn!("company: the visits could not be written down: {e}");
    }
}

impl App {
    pub(crate) fn company_allows(&self, peer: u32) -> bool {
        self.net.company.host.as_ref().is_some_and(|door| door.gate.admitted(peer).is_some())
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
        let store = load().ok_or_else(|| "Could not read the companies on this computer.".to_string())?;
        let company = store.get(id).cloned().ok_or_else(|| format!("Company {id} was not found on this computer."))?;
        if role == omsi_net::Role::Host {
            let name = company.name.clone();
            match Gate::new(company) {
                Some(gate) => {
                    log::info!(
                        "company: this session is for the members of {}",
                        gate.company().name
                    );
                    self.net.company.host = Some(Door {
                        gate,
                        since: Instant::now(),
                        reloaded: Instant::now(),
                        waiting: HashMap::new(),
                        duty_given: HashSet::new(),
                    });
                }
                None => return Err(format!("{} is not signed by its owner. Open it in the launcher before hosting.", name)),
            }
        } else {
            // (the owner's own key, or the one this player asked in with)
            let key = store
                .key_of(id)
                .or_else(|| Key::from_hex(&store.member_seed));
            match key {
                Some(key) => {
                    self.net.company.pass = Some(Member {
                        company: id.to_string(),
                        key,
                        said_as: None,
                    })
                }
                None => return Err(format!("This computer has no membership key for {}.", company.name)),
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
        // what the company says now
        if door.reloaded.elapsed() >= RELOAD {
            door.reloaded = Instant::now();
            let id = door.gate.company().id.clone();
            // (the time the members have been here, written down every few seconds)
            record(&id, &door.gate.stays());
            if let Some(c) = load().and_then(|s| s.get(&id).cloned()) {
                for gone in door.gate.update(c) {
                    let name = door.gate.company().name.clone();
                    lan.kick(gone, &format!("you are no longer in {name}"), false);
                    door.duty_given.remove(&gone);
                }
            }
        }
        let name = door.gate.company().name.clone();
        let peers: Vec<(u32, bool, String)> = lan
            .peers()
            .map(|p| (p.pose.id, p.has_info, p.pose.bus.clone()))
            .collect();
        let here: HashSet<u32> = peers.iter().map(|p| p.0).collect();
        door.waiting.retain(|id, _| here.contains(id));
        door.duty_given.retain(|id| here.contains(id));
        record(&door.gate.company().id.clone(), &door.gate.sweep(&here));
        for (id, has_info, bus) in peers {
            if !has_info {
                continue;
            }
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
            // the line: once per player, as a duty from the dispatch
            if !door.duty_given.contains(&id) {
                door.duty_given.insert(id);
                if let Some(l) = given.and_then(|g| g.line) {
                    if !l.tour.is_empty() {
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
    }

    /// A `company-…` command of player `from`.
    pub(crate) fn company_command(&mut self, from: u32, text: &str) {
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
