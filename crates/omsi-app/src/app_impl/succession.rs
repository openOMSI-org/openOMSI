//! A room goes on when its host leaves (`omsi_lan::heirs`): the first in line hosts it from now
//! on, on the map it has open, and the others follow without being asked.

use super::*;
use omsi_lan::handover::PreparedJoin;
use omsi_lan::heirs::{self, Heirs, Population, Search, Step};
use omsi_net::{LanSession, Role};
use omsi_shared_company::room::{self, Next};
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Default)]
pub(crate) struct Succession {
    pub(crate) heirs: Heirs,
    lost: Option<Search>,
    timetable: Option<Receiver<schedule::Schedule>>,
    /// The way from a room beside the company's back into that one, and the session it leaves.
    back: Option<(u64, Receiver<Result<PreparedJoin, String>>)>,
    said: Option<Instant>,
}

const SAY_AGAIN: std::time::Duration = std::time::Duration::from_secs(30);

fn wanted() -> bool {
    room::is_kept() || omsi_cfg::flags::OMSI_LAN_HANDOVER.is_set()
}

impl App {
    /// How fit this game is to host the room; none when it will not. (In streamer mode the address
    /// is not to be told to anybody.)
    pub(crate) fn heir_score(&self) -> Option<u8> {
        let agreed = room::goes_on() || omsi_cfg::flags::OMSI_LAN_HANDOVER.is_set();
        (agreed && !self.settings.streamer_mode).then_some(if platform::MOBILE { 1 } else { 2 })
    }

    fn own_population(&self) -> Population {
        Population {
            traffic: self.args.traffic,
            timetable: self.args.schedule && !self.args.no_timetable_buses,
            passengers: self.args.passengers,
        }
    }

    pub(crate) fn tick_succession(&mut self, dt: f32) {
        self.take_late_timetable();
        if !wanted() {
            self.net.succession.back = None;
            return;
        }
        self.replace_silent_host();
        self.go_back();
        let population = self.own_population();
        let willing = self.heir_score().is_some();
        let state = &mut self.net.succession;
        let Some(lan) = self.net.lan.as_mut() else {
            state.lost = None;
            return;
        };
        state.heirs.tick(lan, dt, population, willing);
        if !lan.host_missed() {
            (state.lost, state.said) = (None, None);
            return;
        }
        let (me, knocked) = (lan.my_id, state.heirs.knocked());
        // (a knock from before the host was missed says nothing)
        let gone = lan.host_lost() || knocked && state.lost.is_some();
        let mut search =
            (state.lost.take()).unwrap_or_else(|| Search::new(state.heirs.order(), me));
        let step = search.tick(self.net.room.busy(), gone, || self.room_player());
        let state = &mut self.net.succession;
        if gone && search.waits() && state.said.is_none_or(|t| t.elapsed() > SAY_AGAIN) {
            state.said = Some(Instant::now());
            self.service_msg = Some((
                "The host has left. Looking for the player who goes on with the room".into(),
                8.0,
            ));
        }
        state.lost = Some(search);
        match step {
            Step::Host if willing => self.take_over_room(),
            Step::Host | Step::Wait => {}
            Step::Join(room) => {
                self.net.room.ready = Some(*room);
                self.net.room.accept = true;
            }
        }
    }

    fn go_back(&mut self) {
        let Some(lan) = (self.net.lan.as_ref()).filter(|l| l.role == Role::Host) else {
            self.net.succession.back = None;
            return;
        };
        if self.net.room.busy() {
            return;
        }
        let way = self.net.succession.back.take();
        if let Some((own, rx)) = way.filter(|(own, _)| *own == lan.session) {
            match rx.try_recv() {
                Ok(Ok(room)) => {
                    self.net.room.ready = Some(room);
                    self.net.room.accept = true;
                }
                Ok(Err(why)) => log::info!("LAN: no way back to the company's room yet: {why}"),
                Err(TryRecvError::Empty) => self.net.succession.back = Some((own, rx)),
                Err(TryRecvError::Disconnected) => {}
            }
            return;
        }
        let Some(Next::Join(code)) = room::next() else {
            return;
        };
        let (own, (name, world, planned)) = (lan.session, self.room_player());
        let way = heirs::on_thread("room-back", move || {
            PreparedJoin::connect_for_handover(&code, &name, world, &planned, Some(own))
        });
        self.net.succession.back = way.map(|rx| (own, rx));
    }

    /// The room this game was started into ended before it was let in.
    fn replace_silent_host(&mut self) {
        let silent = self.net.lan.as_ref().is_none_or(LanSession::host_silent);
        let now = silent && !self.net.room.busy();
        let Some(next) = now.then(room::next).flatten() else {
            return;
        };
        self.net.room.look_anew();
        match next {
            Next::Host => self.take_over_room(),
            Next::Join(code) => self.args.lan_join = Some(code),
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
        let heard = self.net.succession.heirs.population();
        let population = heard.unwrap_or_else(|| self.own_population());
        self.args.traffic = population.traffic;
        self.args.schedule = population.timetable;
        self.args.no_timetable_buses = !population.timetable;
        self.args.passengers = population.passengers;
        self.leave_room();
        let before = std::mem::take(&mut self.net.succession);

        let mut config = self.args.lan_config();
        config.set_clock(&self.clock);
        let mut lan = lan::host_on(
            seat,
            &config,
            &lan::AppLanHost {
                args: &self.args,
                world: self.world.as_deref(),
            },
        );
        before.heirs.hand_on(&mut lan);
        lan.set_clock_speed(self.settings.time_sync, self.settings.time_speed);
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

    /// (A game that joined has no timetable unless it drives a duty.)
    fn read_timetable(&mut self) {
        let traffic = self.session.traffic.as_ref();
        let now = traffic.map_or(self.clock.time, |t| t.day_time);
        if let Some(own) = self.session.schedule.as_mut() {
            return own.restart_clock(now, 0);
        }
        let Some(world) = self.world.clone() else {
            return;
        };
        let (root, clock) = (self.args.root.clone(), self.clock.clone());
        self.net.succession.timetable = heirs::on_thread("room-timetable", move || {
            let mut read = schedule::Schedule::new(&root, &world, &clock);
            read.start_transit(world);
            read.restart_clock(now, 0);
            read
        });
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
#[path = "succession_tests.rs"]
mod tests;
