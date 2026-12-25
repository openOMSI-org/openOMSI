//! What the timetable and the rest of the game ask of the traffic and tell it.

use super::*;

impl Traffic {
    /// Take all random AI cars off the road now, keeping timetable buses. Returns how many
    /// vehicles were removed. The configured target is unchanged, so random traffic can
    /// populate the roads again normally.
    pub fn clear_random(&mut self) -> usize {
        let ids: Vec<u64> = self
            .sim
            .cars
            .iter()
            .filter(|c| !c.is_bus())
            .map(|c| c.id)
            .collect();
        let removed = ids.len();
        for id in ids {
            self.remove_car(id);
        }
        removed
    }

    /// Take a car off the road now (the player took over its tour); its renders follow with
    /// `view_sync::apply_traffic`.
    pub fn remove_car(&mut self, id: u64) -> bool {
        let Some(c) = self
            .sim
            .take_off_id(id, omsi_sim::ai_traffic::control::Removal::TakenOver)
        else {
            return false;
        };
        self.drop_sounds(c.id);
        self.events.push(TrafficEvent::Released { id: c.id });
        true
    }

    /// Tell a scheduled bus's script who wants in or out (`PAX_Entry<i>_Req`,
    /// `PAX_Exit<i>_Req`) and who stands in its doorways (`_Busy`): the stock AI door
    /// scripts open the rear doors only for a stop request, which comes from the exit
    /// requests.
    pub fn set_pax_requests(&mut self, id: u64, doors: &crate::humans::DoorWants) {
        if let Some(c) = self.sim.cars.iter_mut().find(|c| c.id == id) {
            crate::humans::Humans::write_door_requests(&mut c.vehicle, doors);
            c.vehicle.stock_ramp.wanted = doors.ramp_req;
        }
    }
}
