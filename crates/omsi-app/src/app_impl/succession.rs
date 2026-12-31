//! A room goes on when its host leaves (`omsi_lan::heirs`): the first in line hosts it from now
//! on, on the map it has open, and the others follow without being asked.

use super::*;
use omsi_lan::handover::PreparedJoin;
use omsi_lan::heirs::{Heir, Heirs, LOOK_FOR, Population};
use omsi_net::Role;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

const TRY_AGAIN: std::time::Duration = std::time::Duration::from_secs(1);

#[derive(Default)]
pub(crate) struct Succession {
    pub(crate) heirs: Heirs,
    lost: Option<Lost>,
    timetable: Option<Receiver<schedule::Schedule>>,
}

struct Lost {
    order: Vec<Heir>,
    me: u32,
    at: usize,
    since: Instant,
    tried: Option<Instant>,
    trying: Option<Receiver<Result<PreparedJoin, String>>>,
}

impl Lost {
    fn next(&mut self) {
        self.at += 1;
        self.since = Instant::now();
        self.tried = None;
        self.trying = None;
    }
}

fn wanted() -> bool {
    omsi_cfg::flags::OMSI_LAN_HANDOVER.is_set()
}

impl App {
    /// How fit this game is to host the room; none when it will not. (In streamer mode the address
    /// is not to be told to anybody.)
    pub(crate) fn heir_score(&self) -> Option<u8> {
        (wanted() && !self.settings.streamer_mode).then_some(if platform::MOBILE { 1 } else { 2 })
    }

    pub(crate) fn tick_succession(&mut self, dt: f32) {
        self.take_late_timetable();
        if !wanted() {
            return;
        }
        let population = Population {
            traffic: self.args.traffic,
            timetable: self.args.schedule && !self.args.no_timetable_buses,
            passengers: self.args.passengers,
        };
        let willing = self.heir_score().is_some();
        let state = &mut self.net.succession;
        let Some(lan) = self.net.lan.as_mut() else {
            state.lost = None;
            return;
        };
        state.heirs.tick_host(lan, dt, population);
        if !willing {
            state.heirs.withdraw(lan);
        }
        if !lan.host_lost() {
            state.lost = None;
            return;
        }
        let lost = state.lost.get_or_insert_with(|| {
            let order = state.heirs.order();
            log::info!("LAN: the host is gone; {} in line", order.len());
            Lost {
                order,
                me: lan.my_id,
                at: 0,
                since: Instant::now(),
                tried: None,
                trying: None,
            }
        });
        let Some(heir) = lost.order.get(lost.at).cloned() else {
            return;
        };
        if heir.id == lost.me {
            lost.next();
            self.take_over_room();
        } else {
            self.follow_heir(&heir.code);
        }
    }

    fn follow_heir(&mut self, code: &str) {
        let Some(lost) = self.net.succession.lost.as_mut() else {
            return;
        };
        if let Some(rx) = lost.trying.take() {
            match rx.try_recv() {
                Ok(Ok(room)) => {
                    log::info!("LAN: found the next host of the room");
                    self.net.room.ready = Some(room);
                    self.net.room.accept = true;
                }
                Ok(Err(why)) => log::info!("LAN: the next host does not answer yet: {why}"),
                Err(TryRecvError::Empty) => lost.trying = Some(rx),
                Err(TryRecvError::Disconnected) => {}
            }
            return;
        }
        if lost.since.elapsed() > LOOK_FOR {
            log::info!("LAN: the next host never came; on to the one after");
            return lost.next();
        }
        if self.net.room.busy() || lost.tried.is_some_and(|t| t.elapsed() < TRY_AGAIN) {
            return;
        }
        lost.tried = Some(Instant::now());
        let (tx, rx) = channel();
        lost.trying = Some(rx);
        let (name, world, planned) = self.room_player();
        let code = code.to_string();
        let started = std::thread::Builder::new()
            .name("room-heir".into())
            .spawn(move || {
                let _ = tx.send(PreparedJoin::connect(&code, &name, world, &planned));
            });
        if let Err(e) = started {
            log::warn!("LAN: cannot look for the next host: {e}");
        }
    }

    fn take_over_room(&mut self) {
        let began = Instant::now();
        if self.settings.streamer_mode {
            return;
        }
        let Some(seat) = self.net.succession.heirs.take_seat() else {
            return;
        };
        let population = self.net.succession.heirs.population();
        self.args.traffic = population.traffic;
        self.args.schedule = population.timetable;
        self.args.no_timetable_buses = !population.timetable;
        self.args.passengers = population.passengers;
        self.leave_room();
        self.net.succession = Default::default();

        let mut config = self.args.lan_config();
        let (day, month) = self.clock.day_month();
        config.date = Some(format!("{:04}-{month:02}-{day:02}", self.clock.year));
        config.day_of_year = None;
        let s = self.clock.time as u32;
        config.time = format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60);
        let mut lan = lan::host_on(
            seat,
            &config,
            &lan::AppLanHost {
                args: &self.args,
                world: self.world.as_deref(),
            },
        );
        lan.clock_speed = if self.settings.time_sync {
            1.0
        } else {
            self.settings.time_speed.clamp(1.0, 30.0)
        };
        self.net.mods_server = lan::share_mods(&mut config, &mut lan);
        self.args.lan_host = lan.local_addr().map(|a| a.port());
        self.net.lan = Some(lan);
        self.net.session_buses = None;
        self.enable_room_population();
        if let Some(t) = self.session.traffic.as_mut() {
            t.target = population.traffic;
            t.no_timetable_buses = !population.timetable;
            t.lights_only = population.traffic == 0 && !population.timetable;
        }
        if let Some(h) = self.session.humans.as_mut() {
            h.avatar_only = !population.passengers;
        }
        if population.timetable {
            self.read_timetable();
        }
        log::info!(
            "LAN: this game hosts the room now ({population:?}, {:.0} ms)",
            began.elapsed().as_secs_f64() * 1000.0
        );
    }

    /// A game that joined has no timetable unless it drives a duty.
    fn read_timetable(&mut self) {
        let Some(world) = self
            .world
            .clone()
            .filter(|_| self.session.schedule.is_none())
        else {
            return;
        };
        let (root, clock) = (self.args.root.clone(), self.clock.clone());
        let (tx, rx) = channel();
        self.net.succession.timetable = Some(rx);
        let started = std::thread::Builder::new()
            .name("room-timetable".into())
            .spawn(move || {
                let mut read = schedule::Schedule::new(&root, &world, &clock);
                read.start_transit(world);
                let _ = tx.send(read);
            });
        if let Err(e) = started {
            log::warn!("LAN: cannot read the timetable: {e}");
        }
    }

    fn take_late_timetable(&mut self) {
        let Some(rx) = self.net.succession.timetable.take() else {
            return;
        };
        match rx.try_recv() {
            Ok(read) if self.net.lan.as_ref().is_some_and(|l| l.role == Role::Host) => {
                self.session.schedule.get_or_insert(read);
                self.enable_room_population();
            }
            Err(TryRecvError::Empty) => self.net.succession.timetable = Some(rx),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    /// A client in line for the room, and the code of the session it is in.
    fn heir() -> (App, omsi_net::SessionCode) {
        let mut app = crate::assemble_app(Args::parse_from(["openomsi"]), Default::default());
        let host = omsi_net::LanSession::host(0, "host", Default::default(), true).unwrap();
        let code = host.code().unwrap();
        let at = std::net::SocketAddr::from(([127, 0, 0, 1], code.port));
        let mut lan = omsi_net::LanSession::join_addr(
            vec![at],
            Some(code.session),
            "client",
            Default::default(),
        )
        .unwrap();
        let heirs = &mut app.net.succession.heirs;
        assert!(heirs.on_command(&mut lan, 1, "heir?", Some(2)));
        assert!(heirs.on_command(&mut lan, 1, "heir-world 25 0 1 1", Some(2)));
        app.net.lan = Some(lan);
        app.args.lan_join = Some(code.encode());
        (app, code)
    }

    #[test]
    fn a_client_in_streamer_mode_does_not_host() {
        let (mut app, code) = heir();
        app.settings.streamer_mode = true;
        app.take_over_room();
        let lan = app.net.lan.as_ref().unwrap();
        assert_eq!((lan.role, lan.session), (Role::Client, code.session));
        assert!(app.args.lan_host.is_none());
    }

    #[test]
    fn a_client_hosts_the_room_with_what_the_host_simulated() {
        let (mut app, code) = heir();
        app.settings.streamer_mode = false;
        app.take_over_room();
        let lan = app.net.lan.as_ref().unwrap();
        assert_eq!(lan.role, Role::Host);
        assert_ne!(lan.session, code.session);
        assert_eq!(app.args.lan_host, lan.local_addr().map(|a| a.port()));
        assert!(app.args.lan_join.is_none());
        assert_eq!(app.args.traffic, 25);
        assert!(app.args.passengers && !app.args.schedule);
    }
}
