//! CPU-only traffic and passenger simulation loop.
//!
//! This deliberately reuses the production `TrafficSim` and `PeopleSim`
//! implementations from omsi-sim. No renderer, camera, sound mixer, local
//! player bus, GPU buffer or presentation scene is needed to advance a tick.
//!
//! This is not yet a replacement for the game server: map collision surfaces,
//! signal programs, timetables and LAN snapshot transfer must be fully wired
//! before a new host process can admit clients.

use crate::passenger_dispatch::PassengerDispatch;
use omsi_sim::ai_traffic::TrafficSim;
use omsi_sim::people::PeopleSim;
use omsi_sim::world_data::WorldCell;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

/// Authoritative CPU simulation shared by a future dedicated host process.
pub struct CpuSimulation {
    pub world: Arc<WorldCell>,
    pub traffic: TrafficSim,
    pub people: PeopleSim,
    passenger_dispatch: PassengerDispatch,
}

impl CpuSimulation {
    /// Install authoritative multiplayer interest and passenger ownership
    /// before the next physics step. A purely offline simulation may omit it.
    pub fn sync_host_clients(
        &mut self,
        session: &mut omsi_net::LanSession,
    ) -> crate::interest::InterestUpdate {
        crate::interest::update_host_interest_with_dispatch(
            session,
            &mut self.traffic,
            &mut self.people,
            &mut self.passenger_dispatch,
        )
    }

    /// Current player-bus occupancy and observed boarding/alighting deltas.
    /// These counts originate in the players' own vehicle Pose updates.
    pub fn player_passenger_totals(&self) -> (usize, u64, u64, u64) {
        self.passenger_dispatch.totals()
    }

    /// One reported onboard count and observed boarding/alighting deltas per
    /// connected LAN bus, without exposing player names or network addresses.
    pub fn player_passenger_counts(&self) -> Vec<(u32, u32, u64, u64)> {
        self.passenger_dispatch.per_bus()
    }

    pub fn new(root: &Path, world: Arc<WorldCell>, traffic: TrafficSim, max_people: usize) -> Self {
        Self {
            world,
            traffic,
            people: PeopleSim::new(root, max_people),
            passenger_dispatch: PassengerDispatch::default(),
        }
    }

    /// Number the vehicles and people from where `old`, the simulation this one takes the place
    /// of, left off: those who play know them by their number, and showed a new car as the one
    /// that had it before.
    pub fn number_on_from(&mut self, old: &Self) {
        self.traffic.next_id = self.traffic.next_id.max(old.traffic.next_id);
        self.people.next_id = self.people.next_id.max(old.people.next_id);
    }

    /// Advance one fixed simulation tick. Snapshot a consistent WorldData
    /// before invoking the same traffic and passenger code as the client.
    /// The caller is responsible for scheduling real time and publishing LAN
    /// snapshots; neither step is done by drawing the world.
    pub fn step(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 || dt > 0.1 {
            log::warn!("headless simulation: ignoring invalid tick dt={dt}");
            return;
        }
        let started = Instant::now();
        let snapshot = self.world.snapshot();
        // The graphical host supplies its streamed collision world to the AI planner.
        // Keep the CPU host on the same snapshot, including after tile/Chrono replacement.
        // Merely installing collision data for passengers does not enable scenery avoidance.
        self.traffic.occluders = Some(Arc::clone(&snapshot.lists.collision));
        // Mirror the graphical host's ordering: AI road traffic must see
        // the previous committed pedestrian positions before planning its
        // own movement. Never reuse stale pedestrian collision buffers.
        self.people.strollers_into(&mut self.traffic.walkers);
        self.people.on_foot_into(&mut self.traffic.people);
        let players = self.people.walkers_at.iter().map(|w| (w.0, w.1, false));
        self.traffic.people.extend(players);
        self.traffic.advance(dt, None);
        self.people
            .tick_inner(dt, &*snapshot, None, Some(&self.traffic));
        self.people
            .tick_done(dt, &*snapshot, started.elapsed().as_secs_f64() * 1000.0);
        self.people.ask_traffic(&mut self.traffic);
        if self.people.density <= 0.0 {
            // (no passengers here: the buses call at every stop, not at none)
            self.traffic.stop_wishes = None;
        }
    }

    /// Call after the host has serialized its authoritative network updates.
    /// Visual events and AI sound notifications are unnecessary on a dedicated
    /// server and otherwise accumulate without a render/audio consumer.
    pub fn discard_presentation_events_after_publish(&mut self) {
        self.people.bodies.ops.clear();
        self.traffic.retired.clear();
        self.traffic.honked.clear();
        self.people.stamped.clear();
        self.people.sale_events.clear();
        self.people.sales.clear();
        self.people.voice_lines.clear();
        self.people.footfalls.clear();
        for car in &mut self.traffic.cars {
            car.vehicle.drop_fired_sounds();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use omsi_sim::ai_traffic::setup::RandomTypes;
    use omsi_sim::traffic::Network;
    use omsi_sim::world_data::WorldData;

    fn empty_simulation() -> CpuSimulation {
        let world = Arc::new(WorldCell::new(WorldData::default()));
        let random = RandomTypes {
            types: Vec::new(),
            groups: Vec::new(),
            group_curves: false,
            group_uvg: Vec::new(),
            uvg_defaults: Vec::new(),
        };
        let traffic = crate::traffic::assemble(
            Path::new("."),
            Network::default(),
            random,
            Vec::new(),
            Vec::new(),
            0,
        );
        CpuSimulation::new(Path::new("."), world, traffic, 0)
    }

    #[test]
    fn traffic_and_people_advance_on_the_same_cpu_world_snapshot() {
        let mut host = empty_simulation();
        assert!(host.people.people.is_empty());
        for _ in 0..60 {
            host.step(1.0 / 60.0);
            host.discard_presentation_events_after_publish();
        }
        assert!(host.people.people.is_empty());
        assert!(host.traffic.cars.is_empty());
        assert!((host.people.time - 1.0).abs() < 0.001);
        assert!(host.people.bodies.ops.is_empty());
    }

    /// A world built again gives no car or person a number an earlier one had.
    #[test]
    fn a_new_world_numbers_on() {
        let mut old = empty_simulation();
        (old.traffic.next_id, old.people.next_id) = (40, 700);
        let mut new = empty_simulation();
        new.number_on_from(&old);
        assert_eq!((new.traffic.next_id, new.people.next_id), (40, 700));
        new.people.next_id = 900;
        new.number_on_from(&old);
        assert_eq!(new.people.next_id, 900);
    }

    #[test]
    fn headless_traffic_never_keeps_ghost_pedestrian_obstacles() {
        let mut host = empty_simulation();
        host.traffic.walkers.push((0, 5.0));
        host.traffic.people.push((
            glam::DVec3::new(100.0, 100.0, 0.0),
            glam::DVec2::ZERO,
            false,
        ));
        host.step(1.0 / 60.0);
        assert!(host.traffic.walkers.is_empty());
        assert!(host.traffic.people.is_empty());
    }

    #[test]
    fn traffic_knows_the_players_on_foot() {
        let mut host = empty_simulation();
        let (at, velocity) = (glam::DVec3::new(5.0, 6.0, 0.0), glam::DVec2::new(1.0, 0.0));
        host.people.walkers_at.push((at, velocity));
        host.step(1.0 / 60.0);
        assert_eq!(host.traffic.people, [(at, velocity, false)]);
    }

    #[test]
    fn invalid_step_cannot_corrupt_the_simulation_clock() {
        let mut host = empty_simulation();
        host.step(f32::NAN);
        host.step(-1.0);
        host.step(2.0);
        assert_eq!(host.people.time, 0.0);
        host.step(1.0 / 60.0);
        assert!(host.people.time > 0.0);
    }
}
