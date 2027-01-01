use super::TrafficSim;
use crate::incidents::{Frequency, Kind, Scheduler};
use crate::road_closures::Barrier;
use crate::traffic::{LaneKey, LaneKind};
use glam::DVec3;
use std::collections::HashSet;

const DEFAULT_SEED: u64 = 0x2745_1c1d;
const CHECK_INTERVAL: f64 = 1.0;
const MIN_LANE_LEN: f32 = 40.0;
const PLAYER_CLEAR_M: f64 = 40.0;
const CAR_CLEAR_M: f64 = 12.0;
const INCIDENT_LOOK: f32 = 120.0;
const INCIDENT_CLEARANCE: f32 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacedIncident {
    pub id: u64,
    pub kind: Kind,
    pub lane_key: LaneKey,
    pub s: f32,
    pub at: DVec3,
    pub heading: f32,
    pub width: f32,
}

#[derive(Debug, Clone)]
pub struct WorldIncidents {
    scheduler: Scheduler,
    placed: Vec<PlacedIncident>,
    active_keys: HashSet<LaneKey>,
    generation: u64,
    last_check: Option<f64>,
}

impl Default for WorldIncidents {
    fn default() -> Self {
        Self {
            scheduler: Scheduler::new(Frequency::Off, DEFAULT_SEED),
            placed: Vec::new(),
            active_keys: HashSet::new(),
            generation: 0,
            last_check: None,
        }
    }
}

impl WorldIncidents {
    pub fn frequency(&self) -> Frequency {
        self.scheduler.frequency()
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn is_empty(&self) -> bool {
        self.placed.is_empty()
    }

    pub fn active(&self) -> &[PlacedIncident] {
        &self.placed
    }

    pub fn set_frequency(&mut self, frequency: Frequency, now: f64) {
        if frequency == self.scheduler.frequency() {
            return;
        }
        self.scheduler.set_frequency(frequency, now);
        self.last_check = None;
        if !self.placed.is_empty() || !self.active_keys.is_empty() {
            self.placed.clear();
            self.active_keys.clear();
            self.generation += 1;
        }
    }

    pub fn barriers(&self) -> Vec<Barrier> {
        self.placed
            .iter()
            .map(|p| Barrier {
                at: p.at,
                heading: p.heading,
                width: p.width.max(2.5),
            })
            .collect()
    }

    fn rebuild_keys(&mut self) {
        self.active_keys.clear();
        self.active_keys
            .extend(self.placed.iter().map(|p| p.lane_key));
        self.generation += 1;
    }
}

impl TrafficSim {
    pub fn set_incidents_frequency(&mut self, frequency: Frequency) {
        self.incidents.set_frequency(frequency, self.time as f64);
        self.sync_incident_closures();
    }

    fn sync_incident_closures(&mut self) {
        if self.lane_closures.incident_gen != self.incidents.generation {
            self.lane_closures.set_incidents(
                self.incidents.active_keys.iter().copied(),
                self.incidents.generation,
            );
        }
    }

    pub(super) fn step_incidents(&mut self) {
        self.sync_incident_closures();
        let freq = self.incidents.scheduler.frequency();
        if freq == Frequency::Off && self.incidents.placed.is_empty() {
            return;
        }
        let now = self.time as f64;
        if self
            .incidents
            .last_check
            .is_some_and(|t| now >= t && now < t + CHECK_INTERVAL)
        {
            return;
        }
        self.incidents.last_check = Some(now);

        let wants_new = self.incidents.scheduler.active().len() < freq.most_at_once()
            && self
                .incidents
                .scheduler
                .next_in(now)
                .is_some_and(|wait| wait <= 0.0);
        let candidates = if wants_new {
            self.incident_candidates()
        } else {
            Vec::new()
        };
        let places: Vec<DVec3> = candidates.iter().map(|c| c.2).collect();
        self.incidents.scheduler.step(now, &places);

        let before_ids: Vec<u64> = self.incidents.placed.iter().map(|p| p.id).collect();
        let mut changed = false;
        self.incidents.placed.retain(|p| {
            let keep = self
                .incidents
                .scheduler
                .active()
                .iter()
                .any(|i| i.id == p.id);
            if !keep {
                log::info!("road incident cleared: {:?} #{}", p.kind, p.id);
                changed = true;
            }
            keep
        });
        for inc in self.incidents.scheduler.active() {
            if before_ids.contains(&inc.id) {
                continue;
            }
            let Some(&(lane_key, s, at, heading, width)) =
                candidates.iter().find(|c| c.2 == inc.at)
            else {
                continue;
            };
            log::info!(
                "road incident started: {:?} #{} at ({:.1}, {:.1}) for {:.0}s",
                inc.kind,
                inc.id,
                at.x,
                at.y,
                (inc.until - inc.from).max(0.0)
            );
            self.incidents.placed.push(PlacedIncident {
                id: inc.id,
                kind: inc.kind,
                lane_key,
                s,
                at,
                heading,
                width,
            });
            changed = true;
        }
        if changed {
            self.incidents.rebuild_keys();
            self.sync_incident_closures();
        }
    }

    fn incident_candidates(&self) -> Vec<(LaneKey, f32, DVec3, f32, f32)> {
        let player_at = self.player.map(|p| p.0);
        let mut out = Vec::new();
        for lane in &self.net.lanes {
            if lane.kind != LaneKind::Street
                || lane.invisible
                || lane.closed
                || lane.ring
                || lane.source == 2
                || lane.length() < MIN_LANE_LEN
            {
                continue;
            }
            let Some(key) = lane.key else { continue };
            if self.incidents.active_keys.contains(&key) || self.lane_closures.plugin_closed(&key) {
                continue;
            }
            let s = lane.length() * 0.5;
            let (at, heading) = lane.at(s);
            if player_at.is_some_and(|p| p.distance(at) < PLAYER_CLEAR_M) {
                continue;
            }
            if self
                .cars
                .iter()
                .any(|c| c.vehicle.position.distance(at) < CAR_CLEAR_M)
            {
                continue;
            }
            out.push((key, s, at, heading, lane.width));
        }
        out
    }

    /// Once a car is well over into another lane, what stands in the old one no longer holds it.
    fn incident_ahead(&self, i: usize) -> Option<f32> {
        if self.incidents.placed.is_empty() {
            return None;
        }
        let car = &self.cars[i];
        let st = &car.state;
        if car.is_rail() || self.net.lanes[st.lane].kind != LaneKind::Street {
            return None;
        }
        let over = st
            .change
            .filter(|c| c.t > 0.4 || (c.bypass && c.wait <= 0.0));
        let (first, s) = over.map_or((st.lane, st.s), |c| (c.to, c.s_to));
        let planned = st.change_plan.iter().copied().filter(|_| over.is_some());
        let own = st.upcoming().filter(|_| over.is_none());
        let mut start = -s;
        for l in std::iter::once(first).chain(planned).chain(own) {
            if start > INCIDENT_LOOK {
                return None;
            }
            let lane = self.net.lanes.get(l)?;
            let nearest = self
                .incidents
                .placed
                .iter()
                .filter(|inc| lane.key == Some(inc.lane_key))
                .map(|inc| start + inc.s)
                .filter(|&d| d > 0.0)
                .min_by(f32::total_cmp);
            if nearest.is_some() {
                return nearest;
            }
            start += lane.length();
        }
        None
    }

    pub(super) fn incident_stop(
        &self,
        i: usize,
        (stop_at, why): (Option<f32>, (&'static str, f32)),
    ) -> (Option<f32>, (&'static str, f32)) {
        let Some(room) = self.incident_room(i) else {
            return (stop_at, why);
        };
        let at = room.max(0.0) + self.cars[i].state.front;
        (
            Some(stop_at.map_or(at, |x| x.min(at))),
            if at < why.1 { ("incident", at) } else { why },
        )
    }

    pub(super) fn incident_room(&self, i: usize) -> Option<f32> {
        let half = self.cars[i].state.length * 0.5;
        self.incident_ahead(i)
            .map(|d| d - half - INCIDENT_CLEARANCE)
    }

    /// Which lane of its route an incident blocks for car `i`, and how far off it is (m).
    pub(super) fn incident_on_route(&self, i: usize) -> Option<(usize, f32)> {
        let st = &self.cars[i].state;
        if self.incidents.placed.is_empty() || st.change.is_some() {
            return None;
        }
        let mut start = -st.s;
        for (k, &l) in st.route.iter().enumerate().skip(st.route_index) {
            let lane = self.net.lanes.get(l)?;
            let placed = self.incidents.placed.iter();
            let nearest = placed
                .filter(|inc| lane.key == Some(inc.lane_key) && start + inc.s > 0.0)
                .map(|inc| start + inc.s - st.front)
                .min_by(f32::total_cmp);
            if let Some(d) = nearest {
                return Some((k, d));
            }
            start += lane.length();
            if start > INCIDENT_LOOK {
                break;
            }
        }
        None
    }
}
