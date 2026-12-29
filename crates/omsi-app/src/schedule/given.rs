//! The player's bus given to the timetable: it drives their trip on.

use super::*;
use omsi_sim::VehicleInstance;
use omsi_sim::ai_traffic::bus_service::Stop;
use omsi_sim::ai_traffic::bus_service::given::Given;
use omsi_sim::ai_traffic::model::BusSetup;

impl Schedule {
    /// The departure and the way on which the AI can drive `duty`'s trip on with the player's
    /// bus `v`. None: the bus is not on its trip's way.
    pub(crate) fn way_for_given(
        &mut self,
        duty: &PlayerDuty,
        v: &VehicleInstance,
        world: &World,
        traffic: &mut Traffic,
    ) -> Option<(usize, GivenTrip)> {
        let i = self.sim.duty_departure(duty)?;
        let way = self.sim.place_given(
            i,
            duty.next_stop,
            duty.at_stop(),
            &Given::of(v),
            &v.ty,
            &*world.data(),
            &mut traffic.sim,
        )?;
        Some((i, way))
    }

    /// The player's bus `v` drives departure `i` on, along `way`, and the tour's next trips:
    /// its id in the traffic.
    pub(crate) fn drive_given_on(
        &mut self,
        (i, way): (usize, GivenTrip),
        v: &VehicleInstance,
        world: &World,
        traffic: &mut Traffic,
        day_time: f64,
    ) -> Option<u64> {
        let p = way.placing;
        let setup = BusSetup {
            route: p.section.clone(),
            stops: p.stops.iter().copied().map(Stop::from_tuple).collect(),
            number: Some((v.number(), v.ident())),
            hof: v.host.hof.clone(),
            timetable: self.sim.ai_timetable(i),
        };
        let (lane, open) = (*p.section.first()?, p.end < p.slots.len());
        let ci = traffic.put_given(
            world,
            v,
            &Given::of(v),
            (lane, p.s),
            Some(setup),
            way.at_stop,
        )?;
        let id = traffic.cars[ci].id;
        self.sim.started(i);
        self.sim.bus_runs(id, i);
        self.sim
            .enter_trip(i, &mut traffic.sim, ci, p.s, day_time, open);
        if open {
            self.sim.carry_later(
                id,
                p.steps,
                p.end,
                &p.stations,
                &p.leave,
                p.served,
                p.station_steps,
            );
        }
        self.sim.give_tour_back(Some(i));
        Some(id)
    }
}
