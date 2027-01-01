//! Parked cars: beside which lanes they stand (see omsi-app's `traffic::parked` for the
//! cars parking in a free space and parked cars pulling out).

use super::planning::lane_open_to;
use super::*;
use crate::ai_motion::PULL_OUT_WAIT;

/// The briskest a car's driver pulls away (m/s², see `personality`).
const BRISK_ACCEL: f32 = 2.3;
/// What a car leaving its space keeps from everything (m): a little under what it drives
/// past parked cars with (`beside` in `way_out_of_space`).
const LEAVING_CLEARANCE: f64 = 0.1;
/// Curves out of a parking space (m), gentlest first.
const LEAVING_RAMPS: [f32; 7] = [16.0, 13.0, 11.0, 9.0, 7.0, 5.5, 4.0];

/// How a car leaves its parking space: the place across the lane it heads for (m, + =
/// right) and the length of the curve that takes it there (m).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WayOut {
    pub target: f32,
    pub ramp: f32,
}

impl TrafficSim {
    /// The gentlest way out of the space at `s`, `lat` metres right of the middle of `lane`,
    /// that touches none of `obstacles`; None: the car is boxed in. `seed` is the one the car
    /// is put on the road with (it chooses its way at a fork).
    pub fn way_out_of_space(
        &self,
        ty: &VehicleType,
        lane: usize,
        s: f32,
        lat: f32,
        seed: u64,
        obstacles: &[Obb],
    ) -> Option<WayOut> {
        let extent = extents(ty, 4.5);
        let (front, rear, half_width) = extent;
        let beside = half_width + 0.9 + 0.15;
        // (where `kerb_and_squeeze` has the car drive past the ones parked further on)
        let target = self
            .parked
            .get(&lane)
            .into_iter()
            .flatten()
            .filter(|&&(at, _)| (3.0..30.0).contains(&(at - s)))
            .filter(|&&(_, l)| (0.9..beside).contains(&l.abs()))
            .map(|&(_, l)| (beside - l.abs()) * -l.signum())
            .fold(0.0f32, |w, n| if n.abs() > w.abs() { n } else { w });
        let mut st = AiState::new(lane, s, seed, &self.laws);
        st.veh_type = ty.def.ai_veh_type;
        st.traffic_pool = self.traffic_pool(ty);
        st.plan_next(&self.net);
        let room = self.open_room(&st);
        LEAVING_RAMPS
            .into_iter()
            .filter(|&r| r + CHANGE_ROOM < room)
            .find_map(|ramp| {
                st.lateral_ramp = (lat, target, st.odometer, ramp);
                let way = st.way(&self.net);
                let mut body = AiBody::new(&ty.def, MotionKind::Road);
                body.place(&|d| way.point(d), None, None, 0.0);
                let clearance = body.sweep_clearance(
                    &|d| way.point(d),
                    0.0,
                    PULL_OUT_WAIT,
                    BRISK_ACCEL,
                    8.0,
                    ramp + front + rear,
                    extent,
                    obstacles,
                    LEAVING_CLEARANCE,
                );
                (clearance >= LEAVING_CLEARANCE).then_some(WayOut { target, ramp })
            })
    }

    /// How far the way of `st` goes on before it is closed to its kind of vehicle.
    fn open_room(&self, st: &AiState) -> f32 {
        let mut d = self.net.lanes[st.lane].length() - st.s;
        let mut last = st.lane;
        for l in st.upcoming() {
            if !lane_open_to(&self.net.lanes[l], st) {
                return d;
            }
            d += self.net.lanes[l].length();
            last = l;
        }
        let next = &self.net.lanes[last].next;
        let closed = |&n: &usize| !lane_open_to(&self.net.lanes[n], st);
        if !next.is_empty() && next.iter().all(closed) {
            d
        } else {
            f32::MAX
        }
    }

    /// Car `id`, just put on the road, stands in its parking space `lat` metres right of its
    /// lane's middle, indicating, and leaves it by `out` after `wait` seconds.
    pub fn leave_space(&mut self, id: u64, lat: f32, out: WayOut, wait: f32) {
        let net = &self.net;
        if let Some(car) = self.cars.iter_mut().find(|c| c.id == id) {
            car.state.lateral = lat;
            car.state.lateral_target = out.target;
            car.state.lateral_ramp = (lat, out.target, car.state.odometer, out.ramp);
            car.body = place_body(net, &car.state, &mut car.vehicle, MotionKind::Road);
            car.pull_out = wait;
            car.leaving_space = true;
            car.state.blinker = 1;
        }
    }

    /// The parked cars of `tiles` are no longer where they were: `sort_parked` gets the ones
    /// that stand there now.
    pub fn forget_parked(&mut self, tiles: &[(i32, i32)]) {
        let there = |p: DVec3| tiles.contains(&crate::world_data::tile_key(p.x, p.y));
        self.parked_waiting.retain(|(p, _)| !there(*p));
        self.speed_cameras.forget_tiles(tiles);
        let net = &self.net;
        for (&l, list) in self.parked.iter_mut() {
            list.retain(|&(s, lat)| {
                let (p, h) = net.lanes[l].at(s);
                let hr = (h as f64).to_radians();
                !there(p + DVec3::new(hr.cos(), -hr.sin(), 0.0) * lat as f64)
            });
        }
    }

    /// Put parked cars onto the lanes they stand in or beside: (distance along the lane,
    /// signed lateral offset, + = right). `cars` are the ones the tiles placed since the last
    /// call; the cars no lane was found for before are tried again where the lanes `added`
    /// just came in.
    pub fn sort_parked(&mut self, cars: Vec<(DVec3, f64)>, added: std::ops::Range<usize>) {
        let mut todo: Vec<(DVec3, f64)> = Vec::new();
        if !added.is_empty() && !self.parked_waiting.is_empty() {
            let cells: hashbrown::HashSet<(i32, i32)> = added
                .clone()
                .flat_map(|i| Network::lane_cells(&self.net.lanes[i]))
                .collect();
            let near = |p: &DVec3| {
                let (cx, cy) = Network::grid_cell(*p);
                (-1..=1).any(|dx| (-1..=1).any(|dy| cells.contains(&(cx + dx, cy + dy))))
            };
            let (retry, keep): (Vec<(DVec3, f64)>, Vec<(DVec3, f64)>) =
                std::mem::take(&mut self.parked_waiting)
                    .into_iter()
                    .partition(|(p, _)| near(p));
            self.parked_waiting = keep;
            todo = retry;
        }
        let new_cars = cars.len();
        todo.extend(cars);
        if todo.is_empty() {
            return;
        }
        let mut on_lanes = 0usize;
        for (p, heading) in todo {
            // a car beside a lane is within a few metres of it: the lanes of the cells
            // around it are enough, and a car in a car park finds none
            let beside = self
                .net
                .nearest_lane_near(p, LaneKind::Street)
                .filter(|(l, _, d)| *d <= (self.net.lanes[*l].width * 0.5).max(1.5) as f64 + 1.6);
            let Some((l, s, _)) = beside else {
                self.parked_waiting.push((p, heading));
                continue;
            };
            let (q, h) = self.net.lanes[l].at(s);
            let hr = (h as f64).to_radians();
            let right = DVec3::new(hr.cos(), -hr.sin(), 0.0);
            let lat = (p - q).dot(right) as f32;
            if lat.abs() < 0.9 && omsi_cfg::flags::OMSI_DEBUG_TRAFFIC.is_set() {
                let lane = &self.net.lanes[l];
                log::info!(
                    "parked car at ({:.1}, {:.1}) stands in lane {l} ({} {:?}, width {:.1}, heading {:.0} there, s {s:.1} of {:.1}, {lat:+.2} m to the side)",
                    p.x,
                    p.y,
                    lane.name,
                    lane.key,
                    lane.width,
                    h,
                    lane.length()
                );
            }
            self.parked.entry(l).or_default().push((s, lat));
            self.speed_cameras.add_parked(p, heading, l, s);
            on_lanes += 1;
        }
        if omsi_cfg::flags::OMSI_DEBUG_TRAFFIC.is_set() {
            log::info!(
                "traffic: {new_cars} parked cars placed, {on_lanes} more stand in or beside a lane ({} in all, {} not beside one)",
                self.parked.values().map(|v| v.len()).sum::<usize>(),
                self.parked_waiting.len()
            );
        }
    }
}

/// A parked car uses the same approximate body as the driving obstacle check:
/// half length 2.3 m, half width 0.9 m, and 0.15 m lateral clearance. A car well
/// off the target lane must not prevent a lane change on a narrow street.
pub fn parked_lane_clear(
    parked: &[(f32, f32)],
    s: f32,
    back: f32,
    ahead: f32,
    half_width: f32,
) -> bool {
    !parked.iter().any(|&(at, lat)| {
        lat.abs() < half_width + 0.9 + 0.15 && at + 2.3 >= s - back && at - 2.3 <= s + ahead
    })
}

#[cfg(test)]
mod tests {
    use super::super::scenario_tests::{Fixture, add_car, traffic};
    use super::*;
    use crate::traffic::LaneBuilder;

    /// The parked cars of a tile that comes in again replace the ones known there, those of
    /// the other tiles stay.
    #[test]
    fn a_parked_car_that_is_gone_no_longer_stands_in_the_lane() {
        let f = Fixture::new();
        let far = crate::world_data::tile_key(0.0, 450.0);
        let pts = vec![DVec3::ZERO, DVec3::new(0.0, 500.0, 0.0)];
        let mut t = traffic(
            &f,
            Network {
                lanes: vec![LaneBuilder::polyline(pts, LaneKind::Street, 3.0)],
                prev: vec![vec![]],
                ..Default::default()
            },
        );
        let car = |y: f64| (DVec3::new(0.3, y, 0.0), 0.0);
        t.sort_parked(vec![car(100.0), car(450.0)], 0..0);
        assert_eq!(t.parked[&0].len(), 2);
        t.forget_parked(&[far]);
        t.sort_parked(vec![car(480.0)], 0..0);
        let at: Vec<f32> = t.parked[&0].iter().map(|p| p.0).collect();
        assert_eq!(at, [100.0, 480.0]);
    }

    /// A car leaves its space in a row only when it gets out past the one in front: bumper to
    /// bumper it stays, with room it drives out and never touches a neighbour - not either
    /// when a car further on, standing closer to the lane, comes into its view on the way.
    #[test]
    fn a_parked_car_leaves_its_space_without_touching_its_neighbours() {
        let f = Fixture::new();
        let (s, lat) = (100.0f32, 1.8f32);
        let row = |gap: f32| -> Vec<Obb> {
            [
                (s - 5.5, lat),
                (s + 4.5 + gap, lat),
                (s + 10.0 + gap, lat),
                (s + 31.0, 1.0),
            ]
            .map(|(y, x)| Obb::vehicle(DVec2::new(x as f64, y as f64), 0.0, 2.25, 2.25, 0.9))
            .to_vec()
        };
        let sim = || {
            let pts = vec![DVec3::ZERO, DVec3::new(0.0, 500.0, 0.0)];
            let mut net = Network {
                lanes: vec![LaneBuilder::polyline(pts, LaneKind::Street, 3.0)],
                ..Default::default()
            };
            net.link(1.5);
            let mut t = traffic(&f, net);
            let cars = row(6.0)
                .iter()
                .map(|o| (o.center.extend(0.0), 0.0))
                .collect();
            t.sort_parked(cars, 0..0);
            t
        };
        let mut t = sim();
        assert_eq!(t.way_out_of_space(&f.ty, 0, s, lat, 1, &row(0.6)), None);
        let on_top = Obb::vehicle(DVec2::new(lat as f64, s as f64 + 1.0), 0.0, 2.25, 2.25, 0.9);
        assert_eq!(t.way_out_of_space(&f.ty, 0, s, lat, 1, &[on_top]), None);

        let row = row(6.0);
        // (every other time a queue holds it up when it is half out)
        for (seed, queue) in (1..20).map(|k| (k, k % 2 == 0)) {
            t = sim();
            let out = t.way_out_of_space(&f.ty, 0, s, lat, seed, &row).unwrap();
            let id = add_car(&mut t, &f, 0, s, seed, Some(0.0));
            t.leave_space(id, lat, out, 2.0);
            if queue {
                add_car(&mut t, &f, 0, s + 9.5, seed, Some(0.0));
                t.cars.last_mut().unwrap().pull_out = 20.0;
            }
            let mut held = 0.0f32;
            for _ in 0..1000 {
                t.tick(0.05, None);
                let c = t.cars.iter().find(|c| c.id == id).unwrap();
                if c.state.s > s + 1.0 && c.leaving_space {
                    held = held.max(c.stopped);
                }
                let me = Obb::vehicle(
                    c.vehicle.position.truncate(),
                    c.vehicle.heading,
                    c.state.front as f64,
                    c.state.rear as f64,
                    c.half_width as f64,
                );
                let gap = row
                    .iter()
                    .map(|o| me.separation(o))
                    .fold(f64::MAX, f64::min);
                assert!(gap > 0.05, "seed {seed}: {gap:.2} m at s {:.1}", c.state.s);
                if c.state.s > s + 60.0 {
                    break;
                }
            }
            assert_eq!(held > 10.0, queue, "seed {seed}: held up {held} s");
            let c = t.cars.iter().find(|c| c.id == id).unwrap();
            assert!(c.state.s > s + 30.0 && !c.leaving_space, "s {}", c.state.s);
            assert!(c.state.lateral.abs() < 0.3, "{} m aside", c.state.lateral);
        }
    }

    /// Where the lane is closed to cars a little further on, a car leaves only with room to
    /// change lanes after its curve.
    #[test]
    fn a_parked_car_stays_where_its_lane_ends_too_soon() {
        let f = Fixture::new();
        let lane = |from: f64, to: f64| {
            let pts = vec![DVec3::new(0.0, from, 0.0), DVec3::new(0.0, to, 0.0)];
            LaneBuilder::polyline(pts, LaneKind::Street, 3.0)
        };
        let mut net = Network {
            lanes: vec![lane(0.0, 120.0), lane(120.0, 500.0)],
            ..Default::default()
        };
        net.lanes[1].no_cars = true;
        net.link(1.5);
        let t = traffic(&f, net);
        let ramp = |s: f32| t.way_out_of_space(&f.ty, 0, s, 1.8, 1, &[]).map(|o| o.ramp);
        assert_eq!(ramp(50.0), Some(16.0));
        assert_eq!(ramp(100.0), Some(5.5));
        assert_eq!(ramp(105.0), None);
    }
}
