//! The depot file of a bus in the random traffic (#3631): a map whose `ailists.cfg` puts a
//! bus into a random group (an old mod bus driving round a busy part of the map, a school
//! or private bus) had it drive with blank displays, as Omsi.exe does - only the timetable
//! gives a bus a depot file. Such a bus now runs with the depot file a plain `[aigroup_2]`
//! bus of the timetable gets (`omsi_sim::timetable_run::pool_depot`: the map's own depot in
//! its folder, else the folder's first), and its displays show that depot's service trip
//! (`[servicetrip]`, the destination of a bus not in service).

use super::Traffic;
use crate::scene::World;
use omsi_sim::VehicleType;
use std::sync::Arc;

impl Traffic {
    /// The depot file a car of type `ty` of the random traffic runs with: None for anything
    /// but a bus, and for a bus whose folder has none or whose depot names no service trip.
    pub(super) fn traffic_bus_hof(
        &mut self,
        world: &World,
        ty: &VehicleType,
    ) -> Option<Arc<omsi_vehicle::Hof>> {
        let path = &ty.def.path;
        let is_bus = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("bus"));
        if !is_bus {
            return None;
        }
        let dir = path.parent()?.to_path_buf();
        if let Some(h) = self.traffic_hofs.get(&dir) {
            return h.clone();
        }
        let found = {
            let d = world.data.peek();
            let names: Vec<&str> = d
                .map
                .ailists
                .groups
                .iter()
                .filter_map(|g| g.hof.as_deref())
                .collect();
            service_trip_depot(&dir, &names)
        }
        .map(Arc::new);
        if let Some(h) = &found {
            log::info!(
                "random traffic: buses of {} show the service trip '{}' of depot {}",
                dir.display(),
                h.service_trip.trim(),
                h.depot_name()
            );
        }
        self.traffic_hofs.insert(dir, found.clone());
        found
    }

    /// Set the displays of random traffic car `id` to its depot's service trip, where it
    /// runs with one (`traffic_bus_hof`).
    pub(super) fn show_service_trip(&mut self, id: u64, hof: &omsi_vehicle::Hof) {
        let Some(car) = self.sim.cars.iter_mut().find(|c| c.id == id) else {
            return;
        };
        set_service_trip(&mut car.vehicle, hof);
    }
}

/// The depot file of the buses in folder `dir` that names a service trip; `names`: the depots
/// the map's own groups name.
fn service_trip_depot(dir: &std::path::Path, names: &[&str]) -> Option<omsi_vehicle::Hof> {
    omsi_sim::timetable_run::pool_depot(dir, names).filter(|h| !h.service_trip.trim().is_empty())
}

/// Bus `v`'s displays set to the service trip of its depot file `hof`: a destination, no line.
pub(super) fn set_service_trip(v: &mut omsi_sim::VehicleInstance, hof: &omsi_vehicle::Hof) {
    omsi_sim::timetable_run::set_ai_destination(v, Some(hof), "", hof.service_trip.trim(), &[]);
}

#[cfg(test)]
#[path = "bus_hof_tests.rs"]
mod tests;
