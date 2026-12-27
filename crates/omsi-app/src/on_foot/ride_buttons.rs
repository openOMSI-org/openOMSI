//! The passenger's buttons of an AI bus the player rides in (#5186): a click on a stop button
//! presses it in the bus's own script, and the bus serves its next stop, as for its riders.

use super::*;
use crate::player::{Reach, pick_in, pick_trailer_in};
use glam::Vec3;

/// How far a rider reaches (m).
const ARM: Reach = Reach(2.0);

/// A button held down in an AI bus: the bus, its coupled part (None: the front one), the event.
pub(crate) type HeldButton = (u64, Option<usize>, String);
/// A button of a bus: its coupled part and event, as in `HeldButton`.
type Button = (Option<usize>, String);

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

/// The stop button of `v` in reach along a ray: its coupled part (None: the front one) and its
/// event. Each part is looked at by itself, so whatever else the ray meets in the front part
/// does not hide a button in the rear one; of two, the one nearer to the eye.
fn button_in(v: &omsi_sim::VehicleInstance, ray: (DVec3, Vec3, f32)) -> Option<Button> {
    let (o, d, spread) = ray;
    let far = |ty: &omsi_sim::VehicleType, at: DVec3, mesh: usize, xf: glam::Mat4| {
        let middle = ty.mesh_bounds.get(mesh).map_or(Vec3::ZERO, |b| b.0);
        (o - at).as_vec3().distance(xf.transform_point3(middle))
    };
    let front = pick_in(v, o, d, spread, ARM, false).and_then(|(i, _)| {
        let event = event_of(&v.ty, i)?;
        let far = far(&v.ty, v.position, i, v.mesh_local_transform(i));
        Some((far, (None, event)))
    });
    let rear = pick_trailer_in(v, o, d, spread, ARM, false).and_then(|((ti, i), _)| {
        let t = &v.trailers[ti];
        let event = event_of(&t.ty, i)?;
        let far = far(&t.ty, t.position, i, t.mesh_local_transform(i));
        Some((far, (Some(ti), event)))
    });
    nearer(front, rear)
}

/// The ray as it would run had the bus been drawn where the simulation has it. The picture shows
/// the traffic a little behind its last step, and the rider's eye with it: at 20 km/h the bus is
/// drawn some 20 cm back, several times the size of a button.
fn in_the_simulation(ray: (DVec3, Vec3, f32), drawn_eye: DVec3, eye: DVec3) -> (DVec3, Vec3, f32) {
    (ray.0 + (eye - drawn_eye), ray.1, ray.2)
}

fn nearer<T>(a: Option<(f32, T)>, b: Option<(f32, T)>) -> Option<T> {
    let both = a.into_iter().chain(b);
    both.min_by(|x, y| x.0.total_cmp(&y.0)).map(|x| x.1)
}

impl App {
    /// The AI bus the player rides in, seen with their own eyes.
    fn ridden_bus(&self) -> Option<u64> {
        let foot = self.session.on_foot.as_ref()?;
        foot.bus_aboard().filter(|_| self.view == "foot")
    }

    /// The stop button under the cursor in the AI bus the player rides in.
    pub(crate) fn ride_button_at_cursor(&self) -> Option<HeldButton> {
        let id = self.ridden_bus()?;
        let mut ray = self.cursor_ray_now()?;
        let eye = self.session.on_foot.as_ref()?.eye_aboard();
        if let Some((cam, eye)) = self.camera.as_ref().zip(eye) {
            ray = in_the_simulation(ray, cam.position, eye);
        }
        let cars = &self.session.traffic.as_ref()?.cars;
        let v = &cars.iter().find(|c| c.id == id && !c.gone)?.vehicle;
        let (part, event) = button_in(v, ray)?;
        Some((id, part, event))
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

    /// The left button pressed over a stop button of the AI bus ridden in; true when it took it.
    pub(crate) fn press_ride_button(&mut self) -> bool {
        let Some(button) = self.ride_button_at_cursor() else {
            return false;
        };
        self.release_ride_button();
        self.fire_in_ai_bus(&button, false);
        self.ask_for_the_next_stop(button.0);
        if let Some(t) = self.session.traffic.as_mut() {
            t.held_button = Some(button);
        }
        true
    }

    /// Bus `id` serves its next stop. A client's AI buses are the host's: asked over the
    /// network, at an exit, as with the keys.
    fn ask_for_the_next_stop(&mut self, id: u64) {
        let client = self.net.lan.as_ref().map(|l| l.role) == Some(omsi_net::Role::Client);
        if client {
            self.request_passenger_door();
        } else if let Some(t) = self.session.traffic.as_mut() {
            log::info!("stop button pressed in AI bus {id}: it serves its next stop");
            t.ring_for_stop(id);
        }
    }

    /// The button held down comes back up.
    pub(crate) fn release_ride_button(&mut self) {
        let held = self.session.traffic.as_mut();
        if let Some(held) = held.and_then(|t| t.held_button.take()) {
            self.fire_in_ai_bus(&held, true);
        }
    }

    /// Once a frame: nobody holds a button of a bus they have left.
    pub(crate) fn ride_button_frame(&mut self) {
        let held = self.session.traffic.as_ref();
        let bus = held.and_then(|t| t.held_button.as_ref()).map(|b| b.0);
        if bus.is_some() && bus != self.ridden_bus() {
            self.release_ride_button();
        }
    }
}

#[cfg(test)]
mod tests;
