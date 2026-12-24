//! The autopilot in the game (#1027): it hands the bus, its trip and the traffic to
//! `omsi_sim::ai_traffic::autopilot` once a tick and holds the pedals and the wheel for it
//! (`Player::plugin_hold`), until the driver takes over.

use super::*;
use omsi_sim::ai_traffic::autopilot::{Autopilot, Bus, Drive, Due, Over};
use omsi_sim::people::pax::Task;
use omsi_sim::people::{BusId, State};

/// The autopilot while it is on.
pub(crate) struct AutoDrive {
    pilot: Autopilot,
    /// The trip its way is of and the state of the lanes it was made from.
    route_of: (usize, u64),
    /// Where the wheel or stick on the desk was when it was switched on.
    wheel_at: Option<f32>,
    /// The indicator it has set.
    indicator: u8,
    steering: f32,
}

impl App {
    /// The autopilot's key: on, on the trip under way, or off.
    pub(crate) fn toggle_autopilot(&mut self) {
        let text = if self.input.autopilot.is_some() {
            self.autopilot_off();
            "Autopilot off"
        } else if self.session.duty.is_none() || self.player.is_none() {
            "The autopilot needs a timetable trip"
        } else {
            if let Some(p) = self.player.as_mut() {
                p.cruise = None;
                self.input.autopilot = Some(AutoDrive {
                    pilot: Autopilot::new(Vec::new()),
                    route_of: (usize::MAX, 0),
                    wheel_at: p.analog.steering,
                    indicator: 0,
                    steering: 0.0,
                });
            }
            "Autopilot on"
        };
        self.service_msg = Some((omsi_ui::tr(text).into_owned(), 3.0));
    }

    /// The driver has the bus again: the wheel is where the autopilot had it.
    fn autopilot_off(&mut self) {
        let Some(a) = self.input.autopilot.take() else {
            return;
        };
        if let Some(p) = self.player.as_mut() {
            p.plugin_hold = None;
            p.axes.steering = a.steering;
            set_indicator(p, a.indicator, 0);
        }
    }

    /// One tick of it, after the duty's.
    pub(crate) fn autopilot_step(&mut self, dt: f32) {
        if self.paused || self.input.autopilot.is_none() {
            return;
        }
        if let Err(text) = self.autopilot_drive(dt) {
            self.autopilot_off();
            self.service_msg = Some((omsi_ui::tr(text).into_owned(), 5.0));
        }
    }

    fn autopilot_drive(&mut self, dt: f32) -> Result<(), &'static str> {
        const OFF: &str = "Autopilot off";
        const NO_WAY: &str = "The autopilot cannot find the way of this trip";
        let doors_open = crate::plugin_io::bus::doors_open(self).unwrap_or(false);
        let (Some(a), Some(p)) = (self.input.autopilot.as_mut(), self.player.as_mut()) else {
            return Err(OFF);
        };
        // (asked of the bus's scripts, so only at a stop)
        let doors = if a.pilot.at_a_stop() {
            let v = &mut p.vehicle;
            (
                crate::player::key_doors_open(v),
                crate::player::door_release_on(v),
            )
        } else {
            (false, None)
        };
        let p = &*p;
        if self.session.on_foot.is_some() || driver_acts(p, a.wheel_at) {
            return Err(OFF);
        }
        let (Some(d), Some(sch), Some(t), Some(w)) = (
            self.session.duty.as_ref(),
            self.session.schedule.as_ref(),
            self.session.traffic.as_mut(),
            self.world.as_ref(),
        ) else {
            return Err("The autopilot needs a timetable trip");
        };
        let route_of = (d.trip_index, t.lanes_generation);
        if a.route_of != route_of {
            a.pilot.set_route(sch.trip_way(w, t, &d.trip().name));
            a.route_of = route_of;
        }
        let Some(bus) = bus_now(p, t.player.as_ref(), doors_open, doors) else {
            return Ok(());
        };
        let stops = &d.trip().stops;
        let due = stops.get(d.next_stop).filter(|s| s.calls()).and_then(|s| {
            Some(Due {
                call: (d.trip_index, d.next_stop),
                position: s.position?,
                side: w.data.peek().stop_side(s.object_id) as u8,
                last: d.next_stop + 1 == stops.len(),
                leaves_in: s.dep - self.clock.time,
                busy: self
                    .session
                    .humans
                    .as_ref()
                    .is_some_and(|h| at_the_doors(&h.sim)),
            })
        });
        let drive = match a.pilot.step(&t.sim, &bus, due.as_ref(), dt) {
            Ok(drive) => drive,
            Err(Over::Arrived) => return Err("The autopilot has reached the last stop"),
            Err(Over::Lost) => return Err(NO_WAY),
            Err(Over::Doors) => return Err(OFF),
        };
        a.steering = drive.steering;
        let was = std::mem::replace(&mut a.indicator, drive.indicator);
        if let Some(p) = self.player.as_mut() {
            if was != drive.indicator {
                set_indicator(p, was, drive.indicator);
            }
            hold(p, &drive);
            if drive.release_key {
                p.door_release();
            }
        }
        if drive.door_key {
            crate::plugin_io::bus::door_key(self, 0);
        }
        Ok(())
    }
}

/// The driver's hands or feet are on the controls.
fn driver_acts(p: &Player, wheel_at: Option<f32>) -> bool {
    let (k, a) = (&p.axes, &p.analog);
    let pedal = |x: Option<f32>| x.is_some_and(|x| x > 0.1);
    let turned = a
        .steering
        .is_some_and(|s| (s - wheel_at.unwrap_or(0.0)).abs() > 0.08);
    k.throttle_key
        || k.brake_key
        || k.left_key
        || k.right_key
        || turned
        || pedal(a.throttle)
        || pedal(a.brake)
}

fn hold(p: &mut Player, d: &Drive) {
    // (a little longer than a tick: with the game's hold gone the bus is the driver's)
    let seconds = 0.5;
    let held = omsi_plugin::HeldControls {
        throttle: Some(d.throttle),
        brake: Some(d.brake),
        clutch: None,
        steering: Some(d.steering),
        seconds,
    };
    p.plugin_hold = Some((held, seconds));
}

/// The indicator from what the autopilot set (`was`) to `want`; one the driver set stays.
fn set_indicator(p: &mut Player, was: u8, want: u8) {
    let lever = p
        .vehicle
        .var("lights_sw_blinker")
        .map_or(0, |v| v.round() as u8);
    if want > 0 && lever != want {
        p.toggle_indicator(want);
    } else if want == 0 && was > 0 && lever == was {
        p.toggle_indicator(was);
    }
}

/// The bus as the autopilot sees it, its size from the box the traffic has of it.
fn bus_now(
    p: &Player,
    seen: Option<&omsi_sim::ai_traffic::model::PlayerBox>,
    doors_open: bool,
    (key_doors_open, released): (bool, Option<bool>),
) -> Option<Bus> {
    let &(centre, heading, half_len, half_width, _) = seen?;
    let v = &p.vehicle;
    let h = heading.to_radians();
    let ahead = (centre - v.position).dot(DVec3::new(h.sin(), h.cos(), 0.0)) as f32;
    let def = &v.ty.def;
    let axle = def.axles.iter().map(|a| a.long).fold(f32::MIN, f32::max);
    Some(Bus {
        position: v.position,
        heading: v.heading,
        speed: v.physics.velocity_kmh() / 3.6,
        front: half_len + ahead,
        rear: half_len - ahead,
        half_width,
        pivot: def.rot_pnt_long,
        wheelbase: (axle - def.rot_pnt_long).clamp(1.0, 15.0),
        lock: def.inv_min_turn_radius,
        doors_open,
        key_doors_open,
        released,
    })
}

/// Somebody is on the way into the player's bus or out of it.
fn at_the_doors(people: &omsi_sim::people::PeopleSim) -> bool {
    people.people.iter().any(|h| match &h.state {
        State::Pax(x) => match x.task {
            Task::ToBus | Task::WalkingToBus => x.bus == Some(BusId::Player),
            Task::InBusToExit => x.inside == Some(BusId::Player),
            _ => false,
        },
        _ => false,
    })
}
