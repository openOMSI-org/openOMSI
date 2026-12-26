//! The passenger's buttons of an AI bus the player rides in (#5186): a click on a stop button
//! presses it in the bus's own script, and the bus serves its next stop, as for its riders.

use super::*;
use crate::player::{Reach, pick_in, pick_trailer_in};

/// How far a rider reaches (m).
const ARM: Reach = Reach(2.0);

/// A button held down in an AI bus: the bus, its coupled part (None: the front one), the event.
pub(crate) type HeldButton = (u64, Option<usize>, String);

/// Whether `event` is a passenger's stop button, by the names OMSI's buses give them:
/// `int_haltewunsch`, `door_haltewunsch_2`, `door_halt_kinderwagen`, `door_rampenwunsch`. The
/// cab's own switches (`cp_haltewunsch_2`) are the driver's.
fn is_stop_button(event: &str) -> bool {
    let e = event.trim().to_ascii_lowercase();
    let asks = ["wunsch", "door_halt", "stoprequest", "stop_request"];
    !e.starts_with("cp_") && asks.iter().any(|a| e.contains(a))
}

fn event_of(ty: &omsi_sim::VehicleType, mesh: usize) -> Option<String> {
    let event = ty.model.meshes[ty.meshes[mesh].def_index]
        .mouse_event
        .clone();
    event.filter(|e| is_stop_button(e))
}

fn fire(v: &mut omsi_sim::VehicleInstance, part: Option<usize>, event: &str) {
    if !part.is_some_and(|ti| v.trigger_part(ti, event)) {
        v.trigger(event);
    }
}

impl App {
    /// The stop button under the cursor in the AI bus the player rides in.
    pub(crate) fn ride_button_at_cursor(&self) -> Option<HeldButton> {
        let foot = self.session.on_foot.as_ref()?;
        let id = foot.bus_aboard().filter(|_| self.view == "foot")?;
        let (o, d, spread) = self.cursor_ray_now()?;
        let cars = &self.session.traffic.as_ref()?.cars;
        let v = &cars.iter().find(|c| c.id == id && !c.gone)?.vehicle;
        if let Some((i, _)) = pick_in(v, o, d, spread, ARM, false) {
            return Some((id, None, event_of(&v.ty, i)?));
        }
        let ((ti, i), _) = pick_trailer_in(v, o, d, spread, ARM, false)?;
        Some((id, Some(ti), event_of(&v.trailers[ti].ty, i)?))
    }

    fn fire_in_ai_bus(&mut self, (id, part, event): &HeldButton, off: bool) {
        let name = if off {
            format!("{event}_off")
        } else {
            event.clone()
        };
        let cars = self.session.traffic.as_mut().map(|t| &mut t.cars);
        if let Some(c) = cars.and_then(|c| c.iter_mut().find(|c| c.id == *id)) {
            fire(&mut c.vehicle, *part, &name);
        }
    }

    /// The left button over a stop button of the AI bus ridden in; true when it took it.
    pub(crate) fn ride_button_click(&mut self, pressed: bool) -> bool {
        if !pressed {
            let held = self
                .session
                .on_foot
                .as_mut()
                .and_then(|f| f.held_button.take());
            if let Some(held) = &held {
                self.fire_in_ai_bus(held, true);
            }
            return held.is_some();
        }
        let Some(button) = self.ride_button_at_cursor() else {
            return false;
        };
        self.fire_in_ai_bus(&button, false);
        let client = self.net.lan.as_ref().map(|l| l.role) == Some(omsi_net::Role::Client);
        if client {
            // (the bus is the host's: asked over the network, at an exit)
            self.request_passenger_door();
        } else if let Some(h) = self.session.humans.as_mut() {
            h.ai_stop_requests.push(button.0);
        }
        if let Some(f) = self.session.on_foot.as_mut() {
            f.held_button = Some(button);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::is_stop_button;

    #[test]
    fn only_the_passengers_buttons_are_theirs() {
        for theirs in [
            "int_haltewunsch",
            "door_haltewunsch_2",
            "Door_Halt_Kinderwagen",
            "door_rampenwunsch",
        ] {
            assert!(is_stop_button(theirs), "{theirs}");
        }
        for the_drivers in [
            "cp_haltewunsch_2",
            "cp_haltewunsch_deaktiviert",
            "drb_halt_next",
        ] {
            assert!(!is_stop_button(the_drivers), "{the_drivers}");
        }
    }
}
