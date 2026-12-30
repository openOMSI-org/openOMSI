//! The depot services: the fuel pump, the bus wash and the repair.

use super::*;

impl App {
    /// The coin or note (#3719) the key pressed hands out: a `give_change_<cents>` of the
    /// app's shortcuts, or one written by its name into the bus's keys (#5092).
    pub(crate) fn change_key(
        &self,
        code: KeyCode,
        shift: bool,
        ctrl: bool,
        alt: bool,
    ) -> Option<f32> {
        use omsi_input::shortcuts::{SHORTCUTS, change_value};
        let shortcut = (SHORTCUTS.iter())
            .filter(|s| change_value(s.id).is_some())
            .find(|s| self.shortcut_hit(s.id, code, shift, ctrl, alt));
        if let Some(s) = shortcut {
            return change_value(s.id);
        }
        let scan = omsi_input::keys::dik_code(code)?;
        let chord = omsi_content::input::chord(shift, ctrl, alt);
        omsi_input::shortcuts::change_bound(&self.player.as_ref()?.bindings, scan, chord)
    }

    /// The shortcuts that act on the player's bus at once: `change`, a coin or note to hand
    /// out (#3719); `cabin`, the passenger compartment set to 20 °C (#1266, for the OMSI 2
    /// tools that expect a key for it), its humidity kept as `set_cabin_temperature` does.
    /// `wave`, a wave to the other drivers; `replay`, the drive shown again (#902);
    /// `autopilot`, that one on or off (#1027).
    pub(crate) fn shortcut_services(
        &mut self,
        change: Option<f32>,
        cabin: bool,
        wave: bool,
        replay: bool,
        autopilot: bool,
    ) {
        if replay {
            self.start_replay();
            return;
        }
        if autopilot {
            self.toggle_autopilot();
        }
        if wave {
            self.wave_to_drivers();
        }
        let Some(p) = self.player.as_mut() else {
            return;
        };
        if let Some(v) = change {
            p.change_values.push(v);
        }
        if cabin {
            p.vehicle.set_cabin_temperature(20.0);
            let msg = omsi_ui::i18n::tr_fill("Passenger compartment set to 20 °C", &[]);
            self.service_msg = Some((msg, 3.0));
        }
    }

    /// The driver waves to the drivers coming the other way (#1920), and those of the
    /// timetable buses wave back.
    pub(crate) fn wave_to_drivers(&mut self) {
        let Some(p) = self.player.as_mut() else {
            return;
        };
        let Some(d) = p.driver.as_mut().filter(|_| self.session.on_foot.is_none()) else {
            return;
        };
        d.wave(0.0, 0, 0.0);
        let ahead = p.vehicle.body_rotation().y_axis.truncate().as_dvec3();
        self.gfx.sim_view.traffic.waved = Some((p.vehicle.position, ahead.truncate()));
    }

    /// The game menu's "Refill the till", standing still (#3464).
    pub(crate) fn refill_till(&mut self) {
        let speed = self.player.as_ref().map(|p| p.vehicle.physics.speed.abs());
        let money = (self.session.humans.as_mut()).and_then(|h| h.sim.money.as_mut());
        let told = match (money, speed) {
            (Some(m), Some(speed)) if speed < 0.3 => {
                m.fill_till();
                "The till is full again"
            }
            _ => "Stop the bus to refill the till",
        };
        self.service_msg = Some((omsi_ui::i18n::tr_fill(told, &[]), 4.0));
    }

    /// One of the depot services of the game menu: "refuel", "wash" or "repair", asked for
    /// by `by` (the `service` event's). The host's are done where the bus stands, and their
    /// repair fills the tank too.
    pub(crate) fn run_service(&mut self, kind: &str, by: &'static str) {
        let Some(w) = self.world.clone() else { return };
        let Some(p) = self.player.as_mut() else {
            return;
        };
        // The pump and the wash run as OMSI's do, `veh_tank` / `veh_wash` every frame
        // while they are on, the tank filling litre by litre (`tick_service`); it had been
        // full the moment the menu was clicked (#1785). (Off a station: the message below.)
        let hosted = by == "host";
        if !hosted && matches!(kind, "refuel" | "wash") && at_petrol_station(&w, &p.vehicle) {
            let name = if kind == "refuel" {
                "veh_tank"
            } else {
                "veh_wash"
            };
            let electric = kind == "refuel" && p.vehicle.electric_charge().is_some();
            if !p.vehicle.service(name, 0.0) && !electric {
                self.service_msg = Some((
                    if kind == "refuel" {
                        format!("this vehicle has no fuel pump handling ({name})")
                    } else {
                        format!("this vehicle has no bus wash handling ({name})")
                    },
                    6.0,
                ));
                return;
            }
            if kind == "wash" {
                p.vehicle.dirt = 0.0;
                p.vehicle.road_dirt = omsi_sim::vehicle::RoadDirt::default();
                p.vehicle.set_engine_var("Dirt_Norm", 0.0);
            }
            let from = filled(&p.vehicle);
            self.session.pumping = Some(Pumping {
                kind: if kind == "refuel" { "refuel" } else { "wash" },
                idle: 0.0,
                from,
                by,
            });
            self.service_msg = Some((
                if electric {
                    "Charging... (drive off to stop)"
                } else if kind == "refuel" {
                    "Refuelling... (drive off to stop)"
                } else {
                    "Washing..."
                }
                .into(),
                4.0,
            ));
            return;
        }
        let one = Args {
            refuel: kind == "refuel" || (hosted && kind == "repair"),
            wash: kind == "wash",
            repair: kind == "repair",
            ..self.args.clone()
        };
        let at_station = hosted || at_petrol_station(&w, &p.vehicle);
        let mut clock = self.clock.clone();
        let msg = run_services(
            &one,
            &mut p.vehicle,
            &mut clock,
            w.global.repair_time_min,
            at_station,
        );
        // (the game minutes the repair took, the team's way there too)
        let repaired = (kind == "repair" && msg.iter().any(|m| m.starts_with("repaired")))
            .then(|| ((clock.time - self.clock.time) / 60.0) as f32);
        while clock.time >= 86400.0 {
            clock.time -= 86400.0;
            clock.next_day();
        }
        if !self.settings.time_sync
            || self
                .net
                .lan
                .as_ref()
                .is_some_and(|l| l.role == omsi_net::Role::Client)
        {
            self.clock = clock;
        }
        p.vehicle.host.clock = self.clock.clone();
        for line in &msg {
            log::info!("{line}");
        }
        if let Some(line) = msg.into_iter().next() {
            self.service_msg = Some((line, 6.0));
        }
        if let Some(minutes) = repaired {
            self.service_event("repair", by, Some(minutes));
        }
    }

    /// Who runs a line of the game menu now: a plugin's `omsi.command`, or the player.
    pub(crate) fn menu_by(&self) -> &'static str {
        if self.integrations.plugin_command {
            "plugin"
        } else {
            "player"
        }
    }

    /// Tell the plugins the player's bus was refuelled, washed, repaired, put back on its
    /// wheels or moved (`service`: `kind`, who did it, and the amount of the kind).
    pub(crate) fn service_event(
        &mut self,
        kind: &'static str,
        by: &'static str,
        amount: Option<f32>,
    ) {
        if self.player.is_none() {
            return;
        }
        service_event(&mut self.integrations.plugin_events, kind, by, amount);
    }
}

impl PlayerPart<'_> {
    /// The running fuel pump or bus wash, one frame of it: its trigger with the frame's
    /// time; done once the tank (the dirt) has not changed for `SERVICE_SETTLE` seconds, and
    /// stopped by driving off. Either way the plugins hear of it (`service`).
    pub(crate) fn tick_service(
        &mut self,
        dt: f32,
        service_msg: &mut Option<(String, f32)>,
        plugin_events: &mut Vec<omsi_plugin::GameEvent>,
    ) {
        const SERVICE_SETTLE: f32 = 1.5;
        let Some(pumping) = *self.pumping else { return };
        let kind = pumping.kind;
        let Some(p) = self.player.as_mut() else {
            *self.pumping = None;
            return;
        };
        let electric = kind == "refuel" && p.vehicle.electric_charge().is_some();
        let amount = |v: &omsi_sim::VehicleInstance| {
            if kind == "refuel" {
                filled(v)
            } else {
                v.var("Dirt_Wiped").unwrap_or(0.0)
            }
        };
        if p.vehicle.physics.velocity_kmh().abs() > 2.0 {
            let now = amount(&p.vehicle);
            *self.pumping = None;
            *service_msg = Some((
                if electric {
                    "Charging stopped"
                } else if kind == "refuel" {
                    "Refuelling stopped"
                } else {
                    "Washing stopped"
                }
                .into(),
                4.0,
            ));
            service_event(
                plugin_events,
                kind,
                pumping.by,
                Some(if kind == "refuel" {
                    now - pumping.from
                } else {
                    now
                }),
            );
            return;
        }
        let before = amount(&p.vehicle);
        if kind == "refuel" {
            p.vehicle.pump(dt);
        } else {
            p.vehicle.service("veh_wash", dt);
        }
        let now = amount(&p.vehicle);
        let idle = if (now - before).abs() > 1e-4 {
            0.0
        } else {
            pumping.idle + dt
        };
        if idle > SERVICE_SETTLE {
            *self.pumping = None;
            let line = if electric {
                format!("charged: {now:.0} %")
            } else if kind == "refuel" {
                format!("refuelled: {now:.0} l in the tank")
            } else {
                format!("washed: dirt {:.0}%", now * 100.0)
            };
            log::info!("{line}");
            *service_msg = Some((line, 6.0));
            service_event(
                plugin_events,
                kind,
                pumping.by,
                Some(if kind == "refuel" {
                    now - pumping.from
                } else {
                    now
                }),
            );
        } else {
            *self.pumping = Some(Pumping { idle, ..pumping });
            if kind == "refuel" {
                let line = if electric {
                    format!("Charging: {now:.0} %")
                } else {
                    format!("Refuelling: {now:.0} l")
                };
                *service_msg = Some((line, 1.0));
            }
        }
    }
}

/// What the pump fills: the litres in the tank, or an electric bus's charge in %.
fn filled(v: &omsi_sim::VehicleInstance) -> f32 {
    v.electric_charge().map_or_else(
        || v.var("engine_tank_content").unwrap_or(0.0),
        |c| c.level * 100.0,
    )
}

/// The plugins hear of a depot service (`service`: what, asked by whom, how much).
fn service_event(
    plugin_events: &mut Vec<omsi_plugin::GameEvent>,
    kind: &'static str,
    by: &'static str,
    amount: Option<f32>,
) {
    use omsi_plugin::InfoValue::{Num, Text};
    let mut args = vec![Text(kind.into()), Text(by.into())];
    args.extend(amount.map(|a| Num(a as f64)));
    crate::plugins::queue_event(plugin_events, "service", args);
}
