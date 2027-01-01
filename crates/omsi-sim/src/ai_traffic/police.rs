//! The police called to an accident (`accident`): a police car comes from out of sight with its
//! siren on (`emergency`), stops short of the scene with its hazards on (`double_park`), and
//! when it is done the vehicles knocked loose go back onto their way. The game puts the car on
//! the road (`police_ways`, `police_sent`); while there is none to send, a call clears the
//! accident at once.

use super::double_park::DoublePark;
use super::*;
use crate::traffic::STOP_LINE_GAP;

/// How far from the scene the car may appear, along its way (m), and how far apart the places
/// looked at are.
const COMES_FROM: (f32, f32) = (150.0, 900.0);
const PLACES_APART: f32 = 40.0;
/// Room left between the car's origin and the ends of the vehicles at the scene (m).
const CLEAR: f64 = 10.0;
/// Held up this close to the scene (m) for `HELD_UP` seconds, the car has arrived.
const CLOSE: f64 = 45.0;
const HELD_UP: f32 = 2.0;
/// How long it stays (s).
pub const STAY: f32 = 45.0;
/// The accident is cleared without it when it has not come by then, or found no place to
/// appear (s).
const COMING_MAX: f32 = 150.0;
const NO_PLACE_MAX: f32 = 8.0;
/// LAN client: the police cars seen and heard as such, the nearest ones.
const SHOWN: usize = 3;
/// Accidents this close together (m) are one scene.
const SAME_SCENE: f64 = 100.0;

#[derive(Debug)]
struct Call {
    /// The vehicles knocked loose.
    cars: Vec<u64>,
    at: DVec3,
    /// Called by this game's player (not a LAN client).
    local: bool,
    police: Option<u64>,
    there: bool,
    left: f32,
}

/// LAN client: this game's call, which the host carries out.
#[derive(Debug)]
struct Asked {
    at: f32,
    /// Police cars already on the road for somebody else.
    others: Vec<u64>,
    car: Option<u64>,
}

#[derive(Debug, Default)]
pub struct Police {
    /// There is a police car to send (set by the game).
    pub available: bool,
    /// The game is reading it still: a call waits for that, and its time does not run.
    pub reading: bool,
    calls: Vec<Call>,
    arrived: bool,
    /// LAN client: the host's police cars on a call, and whether each still drives there.
    mirrored: Vec<(u64, bool)>,
    asked: Option<Asked>,
}

impl Police {
    pub(super) fn attends(&self, car: u64) -> bool {
        self.calls.iter().any(|c| c.cars.contains(&car))
    }

    /// If one of `cars` is at an accident the police were called to, they see to the others
    /// too, except those of an accident not reported yet (`open`).
    pub(super) fn sees_to<T>(&mut self, cars: &[u64], open: &HashMap<u64, T>) -> bool {
        let Some(call) = (self.calls.iter_mut()).find(|c| cars.iter().any(|x| c.cars.contains(x)))
        else {
            return false;
        };
        for &car in cars {
            if !call.cars.contains(&car) && !open.contains_key(&car) {
                call.cars.push(car);
            }
        }
        true
    }

    /// The police are on their way to this game's player.
    pub fn coming(&self) -> bool {
        self.asked.is_some() || self.calls.iter().any(|c| c.local && !c.there)
    }

    /// The police cars on a call, and whether each still drives there.
    pub fn on_duty(&self) -> impl Iterator<Item = (u64, bool)> + '_ {
        let ours = self
            .calls
            .iter()
            .filter_map(|c| Some((c.police?, !c.there)));
        ours.chain(self.mirrored.iter().copied())
    }

    /// LAN client: the session began or ended.
    pub(super) fn session_changed(&mut self) {
        self.mirrored.clear();
        self.asked = None;
    }

    pub fn drives_to_call(&self, car: u64) -> bool {
        self.on_duty().any(|c| c == (car, true))
    }

    /// The police have arrived at an accident of this game's player since the last call, or
    /// it was cleared without them.
    pub fn take_arrived(&mut self) -> bool {
        std::mem::take(&mut self.arrived)
    }

    /// Is `car` the police car of a call that is not over?
    pub fn on_call(&self, car: u64) -> bool {
        self.calls.iter().any(|c| c.police == Some(car))
    }

    /// The calls no car has been sent to yet.
    pub fn waiting(&self) -> Vec<usize> {
        (0..self.calls.len())
            .filter(|&k| self.calls[k].police.is_none())
            .collect()
    }
}

/// A place for the police car to appear, its route from there past the scene, and where on it
/// it stops (route index, distance along that lane).
#[derive(Debug, Clone)]
pub struct PoliceWay {
    pub s: f32,
    pub route: Vec<usize>,
    pub stop: (usize, f32),
}

impl TrafficSim {
    /// LAN client: the host was asked for the police.
    pub(super) fn police_asked(&mut self) {
        if self.police.available {
            self.police.asked = Some(Asked {
                at: self.time,
                others: self.police.mirrored.iter().map(|c| c.0).collect(),
                car: None,
            });
        }
    }

    /// LAN client: the police cars `told` by the host in this step (as `Police::on_duty`).
    /// `eye`: where the player looks from.
    pub fn police_from_host(&mut self, mut told: Vec<(u64, bool)>, eye: DVec3) {
        let police = &mut self.police;
        if let Some(a) = &mut police.asked {
            let new = |c: &&(u64, bool)| c.1 && !a.others.contains(&c.0);
            a.car = a.car.or(told.iter().find(new).map(|c| c.0));
            let waited = self.time - a.at;
            let comes = match a.car {
                Some(car) => told.contains(&(car, true)) && waited < COMING_MAX,
                None => waited < 2.0 * NO_PLACE_MAX,
            };
            if !comes {
                police.asked = None;
            }
        }
        if told.len() > SHOWN {
            let far = |id: u64| {
                let car = self.cars.iter().find(|c| c.id == id);
                car.map_or(f64::MAX, |c| c.vehicle.position.distance(eye))
            };
            told.sort_by(|a, b| far(a.0).total_cmp(&far(b.0)));
            told.truncate(SHOWN);
        }
        let before = std::mem::replace(&mut police.mirrored, told);
        for (id, _) in before.iter().chain(&police.mirrored) {
            let drives = police.mirrored.contains(&(*id, true));
            if let Some(c) = self.cars.iter_mut().find(|c| c.id == *id) {
                c.vehicle.set_var("TrafficPriority", drives as i32 as f32);
                if !drives {
                    c.vehicle.set_var("Folgetonhorn_timer", 0.0);
                }
            }
        }
    }

    pub(super) fn call_police(&mut self, cars: Vec<u64>, local: bool) {
        let first = cars.first().and_then(|&id| self.car_pose(id));
        let Some((at, _)) = first.filter(|_| self.police.available) else {
            self.let_go(&cars);
            return;
        };
        let calls = &mut self.police.calls;
        match (calls.iter_mut()).find(|c| (c.at - at).length() < SAME_SCENE) {
            Some(c) => {
                c.cars.extend(cars);
                c.local |= local;
                if c.there {
                    c.left = STAY;
                }
            }
            None => calls.push(Call {
                cars,
                at,
                local,
                police: None,
                there: false,
                left: NO_PLACE_MAX,
            }),
        }
    }

    pub(super) fn let_go(&mut self, ids: &[u64]) {
        for c in (self.cars.iter_mut()).filter(|c| ids.contains(&c.id) && c.body.is_loose()) {
            c.body.set_loose(false);
            c.state.blinker = 0;
        }
    }

    /// Where the police car of call `k` may appear, the nearest first. Lazy: a route and a
    /// stopping place are worked out only for the places looked at.
    pub fn police_ways(&self, k: usize) -> impl Iterator<Item = PoliceWay> + '_ {
        let scene = (self.police.calls.get(k))
            .and_then(|c| self.cars.iter().find(|x| c.cars.contains(&x.id)))
            .map(|c| (c.state.lane, c.state.s));
        // (`invisible` lanes too: on some maps the streets themselves are)
        let open = |l: usize| {
            let l = &self.net.lanes[l];
            l.kind == LaneKind::Street && !l.no_cars && l.density > 0.0
        };
        // from each lane's start to the scene (m), and the lane after it on the way there
        let mut found: HashMap<usize, (f32, Option<usize>)> = HashMap::new();
        let scene_s = scene.map_or(0.0, |c| c.1);
        found.extend(scene.map(|(lane, s)| (lane, (s, None))));
        let mut todo: Vec<usize> = scene.iter().map(|c| c.0).collect();
        while let Some(k) =
            (0..todo.len()).min_by(|&a, &b| found[&todo[a]].0.total_cmp(&found[&todo[b]].0))
        {
            let l = todo.swap_remove(k);
            let d = found[&l].0;
            if d > COMES_FROM.1 {
                continue;
            }
            for &p in &self.net.prev[l] {
                if open(p) && !found.contains_key(&p) {
                    found.insert(p, (d + self.net.lanes[p].length(), Some(l)));
                    todo.push(p);
                }
            }
        }
        let mut places: Vec<(f32, usize, f32)> = Vec::new();
        for (&l, &(d, _)) in &found {
            let mut s = 3.0;
            while s < self.net.lanes[l].length() - 3.0 {
                if (COMES_FROM.0..COMES_FROM.1).contains(&(d - s)) {
                    places.push((d - s, l, s));
                }
                s += PLACES_APART;
            }
        }
        places.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        places.into_iter().filter_map(move |(_, lane, s)| {
            let route: Vec<usize> = std::iter::successors(Some(lane), |l| found[l].1).collect();
            let stop = self.short_of_scene(&route, scene_s)?;
            (stop.0 > 0 || stop.1 > s + 20.0).then_some(PoliceWay { s, route, stop })
        })
    }

    /// The last place on `route` before `scene_s` on its last lane that is clear of the
    /// vehicles at the scene and of junctions.
    fn short_of_scene(&self, route: &[usize], scene_s: f32) -> Option<(usize, f32)> {
        let bodies: Vec<(DVec3, f64)> = (self.cars.iter())
            .filter(|c| c.body.is_loose())
            .map(|c| (c.vehicle.position, 0.5 * c.state.length as f64))
            .chain((self.player.iter().chain(&self.others_now)).map(|p| (p.0, p.2 as f64)))
            .collect();
        for (k, &l) in route.iter().enumerate().rev() {
            if !self.net.crossings[l].is_empty() {
                continue;
            }
            let mut s = if k + 1 == route.len() {
                scene_s
            } else {
                self.net.lanes[l].length() - 5.0
            };
            while s > 0.0 {
                let p = self.net.lanes[l].at(s).0;
                if bodies.iter().all(|b| (b.0 - p).length() > b.1 + CLEAR) {
                    return Some((k, s));
                }
                s -= 2.0;
            }
        }
        None
    }

    /// Car `id`, put on the road at the start of `way`, is the police car of call `k`.
    pub fn police_sent(&mut self, k: usize, id: u64, way: PoliceWay) {
        let (Some(call), Some(car)) = (
            self.police.calls.get_mut(k),
            self.cars.iter_mut().find(|c| c.id == id),
        ) else {
            return;
        };
        call.police = Some(id);
        call.left = COMING_MAX;
        car.state.set_route(&self.net, way.route, way.s);
        car.police = Some(way.stop);
        car.vehicle.set_engine_var("TrafficPriority", 1.0);
    }

    pub(super) fn police_step(&mut self, dt: f32) {
        let mut calls = std::mem::take(&mut self.police.calls);
        calls.retain_mut(|c| self.attend(c, dt));
        self.police.calls = calls;
    }

    /// One step of a call; false once it is over.
    fn attend(&mut self, call: &mut Call, dt: f32) -> bool {
        if call.police.is_some() || !self.police.reading {
            call.left -= dt;
        }
        let car = call.police.and_then(|id| self.index_of.get(&id).copied());
        if let Some(i) = car.filter(|_| !call.there) {
            let c = &self.cars[i];
            let at_stop = c.state.speed < 0.3
                && c.police
                    .is_some_and(|(ri, s)| c.state.route_distance(&self.net, ri, s) < 2.0);
            let held_up = c.stopped > HELD_UP
                && c.passing.is_none()
                && (c.vehicle.position - call.at).length() < CLOSE;
            if at_stop || held_up {
                self.police_stands(i);
                call.there = true;
                call.left = STAY;
                self.police.arrived |= call.local;
            }
        }
        if call.left > 0.0 && (car.is_some() || call.police.is_none()) {
            return true;
        }
        // (nobody came: the player is told that it is over all the same)
        self.police.arrived |= call.local && !call.there;
        self.let_go(&call.cars);
        if let Some(i) = car {
            self.end_drive(i);
            let c = &mut self.cars[i];
            c.double_park = None;
            // (it was not stuck: `reversing`)
            c.stopped = 0.0;
            c.state.hazards = false;
        }
        false
    }

    fn police_stands(&mut self, i: usize) {
        self.end_drive(i);
        let c = &mut self.cars[i];
        c.double_park = Some(DoublePark {
            lane: c.state.lane,
            at: c.state.s,
            left: f32::MAX,
            reply: None,
            police: true,
        });
    }

    /// Siren off, and ordinary traffic from here on.
    fn end_drive(&mut self, i: usize) {
        let c = &mut self.cars[i];
        c.vehicle.set_var("TrafficPriority", 0.0);
        c.vehicle.set_var("Folgetonhorn_timer", 0.0);
        if c.police.take().is_some() {
            let st = &mut c.state;
            st.route.clear();
            st.route_index = 0;
            st.planned_next = None;
            st.ahead.clear();
            st.plan_next(&self.net);
        }
    }

    /// Where a police car on its way to an accident stops, folded into `stop_at` and `why` as
    /// `stop_points` does.
    pub(super) fn police_stop(
        &self,
        i: usize,
        (stop_at, why): (Option<f32>, (&'static str, f32)),
    ) -> (Option<f32>, (&'static str, f32)) {
        let c = &self.cars[i];
        let Some((ri, s)) = c.police else {
            return (stop_at, why);
        };
        let d = c.state.route_distance(&self.net, ri, s);
        let at = d.max(0.0) + c.state.front + STOP_LINE_GAP;
        (
            Some(stop_at.map_or(at, |x| x.min(at))),
            if at < why.1 { ("police", at) } else { why },
        )
    }
}
