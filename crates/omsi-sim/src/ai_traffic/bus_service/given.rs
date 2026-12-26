//! A bus the player gives to the AI: it goes on from where, and how fast, they left it.

use super::BusService;
use crate::ai_traffic::viewer::NEAR_HIDE;
use crate::ai_traffic::{AiCar, TrafficSim};
use crate::traffic::LaneKind;
use glam::DVec3;

/// How far from a bus the way it is to go on along may lie (m), and how far the bus may be
/// turned from it (the cosine: about 53 degrees).
pub const GIVE_REACH: f64 = 7.5;
pub const GIVE_COS: f64 = 0.6;
/// The way and the bus on the same level (m): not the road under a bridge.
const GIVE_LEVEL: f64 = 3.0;

/// The bus as its driver leaves it.
#[derive(Debug, Clone)]
pub struct Given {
    pub at: DVec3,
    /// Degrees, clockwise from north.
    pub heading: f64,
    /// m/s.
    pub speed: f32,
    /// Where its coupled parts are and head.
    pub parts: Vec<(DVec3, f64)>,
}

impl Given {
    pub fn of(v: &crate::VehicleInstance) -> Given {
        Given {
            at: v.position,
            heading: v.heading,
            speed: (v.physics.velocity_kmh() / 3.6).max(0.0),
            parts: v.trailers.iter().map(|t| (t.position, t.heading)).collect(),
        }
    }

    /// How far along `lane` the bus stands and how far from it, when it could drive on there.
    pub fn on_lane(&self, lane: &crate::traffic::Lane) -> Option<(f32, f64)> {
        let (s, _) = lane.nearest_point(self.at)?;
        let (p, h) = lane.at(s);
        let off = self.at - p;
        let turned = (self.heading - h as f64).to_radians().cos();
        let d = off.truncate().length();
        (d <= GIVE_REACH && off.z.abs() <= GIVE_LEVEL && turned >= GIVE_COS).then_some((s, d))
    }
}

impl BusService {
    /// The front stop is where the bus stands now, whatever the kerb there.
    fn stand_at_front_stop(&mut self, s: f32, lateral: f32) {
        if let Some(st) = self.stops.front_mut() {
            (st.s, st.bay) = (s, lateral);
            self.kerb_fitted = Some((st.id, st.ri));
        }
    }
}

impl AiCar {
    /// Its road ended sooner than it could brake: it stands there, its trip given up.
    pub(in crate::ai_traffic) fn stand_at_road_end(&mut self, net: &crate::traffic::Network) {
        self.state.stand_at_end(net);
        if let Some(b) = self.bus.as_mut() {
            b.route_open = false;
            b.stops.clear();
        }
    }
}

impl TrafficSim {
    /// Whether car `i` stays on the road whatever its way: the player gave it to the AI and
    /// is in it or near it.
    pub fn kept(&self, i: usize) -> bool {
        let c = &self.cars[i];
        let near = |d: f64| d < NEAR_HIDE;
        c.given
            && (self.aboard == Some(c.id) || self.nearest_eye(c.vehicle.position).is_some_and(near))
    }

    /// After car `i`'s step: a kept one never leaves, and where its road has ended the player
    /// is told.
    pub(in crate::ai_traffic) fn keep_given(&mut self, i: usize, dt: f32) {
        if !self.kept(i) {
            return;
        }
        let c = &mut self.cars[i];
        c.gone = false;
        let halted = (1.0..1.0 + dt).contains(&c.stopped);
        if halted && c.why.0 == "end" && c.state.route.is_empty() {
            self.road_ended = Some(c.id);
        }
    }

    /// The street a given bus without a trip goes on along: the lane (one for cars if there
    /// is one) and how far along it.
    pub fn lane_for_given(&self, bus: &Given) -> Option<(usize, f32)> {
        crate::traffic::way::lanes_near(&self.net, bus.at.truncate(), GIVE_REACH + 60.0)
            .into_iter()
            .filter_map(|i| {
                let l = &self.net.lanes[i];
                let (s, d) = (l.kind == LaneKind::Street).then(|| bus.on_lane(l))??;
                Some((i, s, d + if l.no_cars { 3.0 } else { 0.0 }))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .map(|(i, s, _)| (i, s))
    }

    /// Car `id`, just put on its lane, stands and moves as the bus the player gave; `at_stop`:
    /// at its first stop, which it serves there.
    pub fn stand_given(&mut self, id: u64, bus: &Given, at_stop: bool) {
        let net = &self.net;
        let Some(c) = self.cars.iter_mut().find(|c| c.id == id) else {
            return;
        };
        c.given = true;
        // (what runs on rails is on its lane already, and stays on it)
        let rail = c.is_rail();
        let lateral = net
            .project_on_route_lateral(&[c.state.lane], bus.at)
            .map_or(0.0, |p| if rail { 0.0 } else { p.2 });
        let st = &mut c.state;
        st.speed = bus.speed;
        st.lateral = lateral;
        if at_stop {
            st.speed = 0.0;
            st.lateral_target = lateral;
            st.lateral_ramp = (lateral, lateral, st.odometer, 1.0);
            if let Some(b) = c.bus.as_mut() {
                b.stand_at_front_stop(st.s, lateral);
            }
        } else {
            st.lateral_target = 0.0;
            let len = (lateral.abs() * 8.0).clamp(8.0, 30.0);
            st.lateral_ramp = (lateral, 0.0, st.odometer, len);
        }
        if rail {
            return;
        }
        for (t, &(at, heading)) in c.vehicle.trailers.iter_mut().zip(&bus.parts) {
            t.set_pose(at, heading);
        }
        let (ground, contact) = (c.vehicle.ground.clone(), c.vehicle.contact.clone());
        let st = &c.state;
        c.body.stand(
            bus.at,
            bus.heading,
            st.speed,
            &|d| st.way_point(net, d),
            ground
                .as_ref()
                .map(|g| g.as_ref() as &dyn Fn(f64, f64) -> Option<f64>),
            contact.as_deref(),
        );
        c.body.apply(&mut c.vehicle);
    }
}
