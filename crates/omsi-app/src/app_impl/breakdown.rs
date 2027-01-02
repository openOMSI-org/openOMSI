//! Waiting for help after a breakdown (#5335): the driver calls the control centre from the
//! game menu, and the workshop or another bus comes after some minutes. `omsi_sim::breakdown`
//! has the times; the trip's report learns of the delay (`Journey::broken_down`).

use super::*;
use omsi_sim::breakdown::{self, Call, Help, News};
use omsi_ui::i18n::tr_fill;
use omsi_ui::tr;

#[derive(Default)]
pub(crate) struct Breakdown {
    call: Option<Call>,
    /// The minutes the workshop and another bus would take, asked as the page opens.
    offers: [f32; 2],
}

/// The menu line's page: what can be sent and how long it takes, or the call under way.
pub(crate) fn rows(app: &App) -> Vec<(String, String)> {
    let state = &app.menus.game_panels.breakdown;
    let driven = app.player.as_ref().map(|p| p.uid);
    if let Some(c) = state.call.filter(|c| driven == Some(c.uid)) {
        let left = tr_fill(
            "Help is on its way: about {minutes} min",
            &[("{minutes}", &c.minutes_left())],
        );
        return vec![
            (left, String::new()),
            (tr("Cancel").into_owned(), "breakdown cancel".into()),
        ];
    }
    let [shop, bus] = state.offers.map(|m| m.ceil() as u32);
    vec![
        (
            tr_fill(
                "The workshop comes to the bus: about {minutes} min",
                &[("{minutes}", &shop)],
            ),
            "breakdown workshop".into(),
        ),
        (
            tr_fill(
                "Another bus takes over: about {minutes} min",
                &[("{minutes}", &bus)],
            ),
            "breakdown bus".into(),
        ),
    ]
}

pub(crate) fn run(app: &mut App, arg: &str) {
    let help = match arg.trim() {
        "workshop" => Help::Workshop,
        "bus" => Help::Replacement,
        "cancel" => {
            app.menus.game_panels.breakdown.call = None;
            app.close_game_menu();
            return;
        }
        _ => return,
    };
    app.close_game_menu();
    app.call_for_help(help);
}

impl App {
    /// The menu has the line: the player drives a bus and wants to wait for help.
    pub(crate) fn may_call_for_help(&self) -> bool {
        self.settings.breakdown_help && self.player.is_some()
    }

    pub(crate) fn open_help(&mut self) {
        let driven = self.player.as_ref().map(|p| p.uid);
        if self
            .menus
            .game_panels
            .breakdown
            .call
            .is_some_and(|c| driven != Some(c.uid))
        {
            self.menus.game_panels.breakdown.call = None;
        }
        self.menus.game_panels.breakdown.offers = self.help_minutes();
        self.open_list(crate::game_lists::ListKind::Breakdown);
    }

    fn help_minutes(&mut self) -> [f32; 2] {
        let way = self
            .world
            .as_ref()
            .map_or(10.0, |w| w.global.repair_time_min);
        let work = self
            .player
            .as_mut()
            .and_then(|p| p.vehicle.repair_minutes());
        [Help::Workshop, Help::Replacement].map(|h| breakdown::minutes(h, way, work))
    }

    fn call_for_help(&mut self, help: Help) {
        let [shop, bus] = self.help_minutes();
        let Some(p) = self.player.as_mut() else {
            return;
        };
        let uid = p.uid;
        let text = if breakdown::broken(&mut p.vehicle) {
            let minutes = if help == Help::Workshop { shop } else { bus };
            let call = Call::new(help, uid, minutes);
            self.menus.game_panels.breakdown.call = Some(call);
            tr_fill(
                "Help is on its way: about {minutes} min",
                &[("{minutes}", &call.minutes_left())],
            )
        } else {
            tr("Nothing is broken on this bus").into_owned()
        };
        self.service_msg = Some((text, 6.0));
    }

    /// One frame of the wait.
    pub(crate) fn step_breakdown(&mut self, dt: f32) {
        let Some(p) = self.player.as_ref() else {
            self.menus.game_panels.breakdown.call = None;
            return;
        };
        let uid = p.uid;
        let standing = p.vehicle.physics.speed.abs() < 0.3;
        if self
            .menus
            .game_panels
            .breakdown
            .call
            .is_some_and(|c| c.uid != uid)
        {
            self.menus.game_panels.breakdown.call = None;
            return;
        }
        if self.clock.paused {
            return;
        }
        let busy = self.menus.pending_placement.is_some();
        let speed = self.time_speed() as f32;
        let Some(call) = self.menus.game_panels.breakdown.call.as_mut() else {
            return;
        };
        match call.step(dt * speed, standing) {
            None => {}
            Some(News::Grumble) => {
                if let Some(h) = self.session.humans.as_mut() {
                    h.grumble_about_the_wait();
                }
            }
            Some(News::Done) => {
                if call.help == Help::Replacement && busy {
                    return;
                }
                let call = *call;
                self.menus.game_panels.breakdown.call = None;
                self.help_done(call);
            }
        }
    }

    /// Another working bus from the depot to send in place of the broken depot bus,
    /// preferring the same model so riders keep their seats.
    fn spare_depot_bus(&self) -> Option<String> {
        let current = self.args.depot.as_deref()?;
        let p = self.player.as_ref()?;
        let offered = crate::lan::server_offers();
        let host_list = self
            .net
            .lan
            .as_ref()
            .is_some_and(|lan| lan.role == omsi_net::Role::Host)
            .then(|| {
                self.net
                    .session_buses
                    .clone()
                    .unwrap_or_else(|| self.args.session_bus_list())
            });
        let here: Vec<&str> = self.session.depot_ids.here().chain(Some(current)).collect();
        let spares: Vec<_> = omsi_launcher_lib::campaign::depot_fleet(&here)
            .into_iter()
            .filter(|(b, out)| {
                !out && offered
                    .as_deref()
                    .is_none_or(|o| crate::lan::offers(o, &b.bus))
                    && host_list
                        .as_deref()
                        .is_none_or(|list| omsi_lan::server_cfg::allows(list, &b.bus))
            })
            .map(|(b, _)| b)
            .collect();
        spares
            .iter()
            .find(|b| crate::depot_bus::is_this_bus(&p.vehicle, &b.bus))
            .or_else(|| spares.first())
            .map(|b| b.id.clone())
    }

    fn help_done(&mut self, call: Call) {
        if self.player.as_ref().is_none_or(|p| p.uid != call.uid) {
            return;
        }
        if call.help == Help::Replacement && self.menus.pending_placement.is_some() {
            self.service_msg = Some((tr("A vehicle is still loading").into_owned(), 4.0));
            return;
        }
        if let Some(j) = self.session.journey.as_mut() {
            j.broken_down(call.waited as f64);
        }
        match call.help {
            Help::Workshop => {
                if let Some(p) = self.player.as_mut() {
                    p.vehicle.repair();
                }
                self.service_event("repair", "player", Some(call.waited / 60.0));
                let text = tr("The workshop has repaired the bus").into_owned();
                self.service_msg = Some((text, 6.0));
            }
            Help::Replacement => {
                match self.spare_depot_bus() {
                    Some(id) => self.take_depot_bus(&id, true),
                    None => self.replace_with_fresh_bus(),
                }
                if let Some(p) = self.menus.pending_placement.as_mut() {
                    p.change_over = true;
                }
            }
        }
    }
}
