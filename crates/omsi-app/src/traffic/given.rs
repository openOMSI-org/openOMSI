//! The player's bus given to the AI: the same bus among the traffic's.

use super::Traffic;
use super::bus_hof::set_service_trip;
use crate::scene::World;
use omsi_sim::VehicleInstance;
use omsi_sim::ai_traffic::bus_service::given::Given;
use omsi_sim::ai_traffic::model::BusSetup;

impl Traffic {
    /// Put the player's vehicle `v`, as they leave it (`bus`), on the road as the AI's `s`
    /// metres into `lane`: its number, paint, depot file, the state of its scripts, its
    /// coupled parts. With `setup` it is a timetable bus; without, it drives on as the random
    /// traffic does, showing its depot's service trip. `at_stop`: standing at its first stop.
    /// Its index. (The options' limits are not asked: the bus was on the road before.)
    pub(crate) fn put_given(
        &mut self,
        world: &World,
        v: &VehicleInstance,
        bus: &Given,
        (lane, s): (usize, f32),
        setup: Option<BusSetup>,
        at_stop: bool,
    ) -> Option<usize> {
        let service_trip = setup.is_none();
        let center = self.sim.viewer.map(|v| v.pos).unwrap_or(bus.at);
        let (kind, seed) = (self.sim.net.lanes.get(lane)?.kind, self.rand());
        let paint = Some(v.host.paint_scheme.flatten());
        let speed = Some(bus.speed);
        let ty = v.ty.clone();
        let id = self.create_car(
            world, center, kind, lane, s, ty, seed, paint, None, speed, setup,
        );
        let ci = self.sim.cars.iter().rposition(|c| c.id == id)?;
        let own = |v: &VehicleInstance| -> Vec<_> {
            v.trailers
                .iter()
                .map(|t| (t.ty.clone(), t.reversed))
                .collect()
        };
        let (parts, has) = (own(v), own(&self.sim.cars[ci].vehicle));
        let same = |a: &(std::sync::Arc<omsi_sim::VehicleType>, bool),
                    b: &(std::sync::Arc<omsi_sim::VehicleType>, bool)| {
            a.0.def.path == b.0.def.path && a.1 == b.1
        };
        if parts.len() != has.len() || !parts.iter().zip(&has).all(|(a, b)| same(a, b)) {
            self.set_trailers(world, ci, &parts);
        }
        let car = &mut self.sim.cars[ci].vehicle;
        if v.host.hof.is_some() {
            car.host.hof = v.host.hof.clone();
        }
        let (vars, strings) = v.script_state();
        car.restore_script_state(&vars, &strings);
        car.restore_car_states(&v.car_states());
        car.set_odometer_km(v.odometer_km());
        (car.dirt, car.road_dirt) = (v.dirt, v.road_dirt);
        if service_trip {
            crate::game_lists::clear_timetable(car);
            if let Some(h) = car.host.hof.clone() {
                set_service_trip(car, &h);
            }
        }
        self.sim.stand_given(id, bus, at_stop);
        Some(ci)
    }
}
