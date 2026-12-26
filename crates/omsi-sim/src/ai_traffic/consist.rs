//! What a vehicle is made of: the parts coupled behind it (a rear section, a trailer), the cars
//! of a train, the track they stand on, and the room they take when it is put on the road. The
//! game and the dedicated server make their vehicles up with it.

use super::*;
use omsi_vehicle::vehicle::{MAX_COUPLED_PARTS, chain_has_part, next_coupled};

impl TrafficSim {
    /// The cars of car `ci`'s train, front to back, each with whether it is turned round
    /// (the first, the one that drives, is not).
    pub fn consist(&self, ci: usize) -> Vec<(Arc<VehicleType>, bool)> {
        let v = &self.cars[ci].vehicle;
        std::iter::once((v.ty.clone(), false))
            .chain(v.trailers.iter().map(|t| (t.ty.clone(), t.reversed)))
            .collect()
    }

    /// The cars of car `ci`'s train turned round, as Omsi.exe turns one for a trip whose
    /// `[trainreverse]` differs from how it stands: its last car leads, each the other way.
    pub fn consist_turned(&self, ci: usize) -> Vec<(Arc<VehicleType>, bool)> {
        self.consist(ci)
            .into_iter()
            .rev()
            .map(|(t, r)| (t, !r))
            .collect()
    }

    /// Where the last car of train `ci` stands on `section`, the way of a trip that runs back:
    /// the lane's place in it, the lane, how far along it, how far (m) off it.
    pub fn tail_on(&self, ci: usize, section: &[usize]) -> Option<(usize, usize, f32, f64)> {
        let v = &self.cars[ci].vehicle;
        let tail = v.trailers.last().map_or(v.position, |t| t.position);
        section
            .iter()
            .enumerate()
            .take(24)
            .filter_map(|(k, &l)| {
                let (s, d) = self.net.lanes[l].nearest_point(tail)?;
                Some((k, l, s, d as f64))
            })
            .min_by(|a, b| a.3.total_cmp(&b.3))
    }

    /// `new`, just put where the last car of train `ci` stands, drives the train on from now on:
    /// the service goes with it (its line and destination are set for the trip it takes on).
    /// Returns the car that drove. The cars behind it are to be coupled anew.
    pub fn lead_with(&mut self, ci: usize, mut new: AiCar, reversed: bool) -> AiCar {
        let old = &mut self.cars[ci];
        new.vehicle.host.hof = old.vehicle.host.hof.clone();
        new.bus = old.bus.take();
        new.state.max_speed_kmh = old.state.max_speed_kmh;
        new.state.length = old.state.length;
        new.state.accel = old.state.accel;
        new.state.decel = old.state.decel;
        new.state.lat_accel = old.state.lat_accel;
        new.state.min_gap = old.state.min_gap;
        new.state.speed = 0.0;
        new.consist_reversed = reversed;
        std::mem::replace(&mut self.cars[ci], new)
    }

    /// The cars coupled behind rail car `ci` stand on the track behind it: back along its lane
    /// and then `behind` (the lanes before it, nearest last).
    pub fn stand_on_track(&mut self, ci: usize, behind: &[usize]) {
        self.seed_rail_trail(ci, behind);
        let c = &mut self.cars[ci];
        let (trail, state, net) = (&c.rail_trail, &c.state, &self.net);
        c.vehicle
            .retrail(0.0, &|d| Some(rail_behind(trail, state, net, d)));
    }

    /// The further cars of a train with the cars of their units, as Omsi.exe creates each car
    /// of a `.zug`: the ones before it (towards the front of the train), the car, the ones
    /// behind it.
    pub fn unit_cars(
        &mut self,
        cars: &[(Arc<VehicleType>, bool)],
    ) -> Vec<(Arc<VehicleType>, bool)> {
        let mut all = Vec::new();
        for (t, rev) in cars {
            let mut front = self.coupled_chain(t, *rev, false);
            front.reverse();
            all.extend(front);
            all.push((t.clone(), *rev));
            all.extend(self.coupled_chain(t, *rev, true));
        }
        all
    }

    /// The whole train `ty` leads (with `rest`, the further cars of a `.zug`), the last car
    /// leading, for a trip that runs it turned round (`[trainreverse]`).
    pub fn train_turned(
        &mut self,
        ty: &Arc<VehicleType>,
        rest: &[(Arc<VehicleType>, bool)],
    ) -> Vec<(Arc<VehicleType>, bool)> {
        let mut all = vec![(ty.clone(), false)];
        all.extend(self.trailer_chain(ty));
        all.extend_from_slice(rest);
        all.into_iter().rev().map(|(t, r)| (t, !r)).collect()
    }

    /// The vehicles coupled behind `ty` (its rear sections, trailers, the cars of a unit),
    /// each with whether it is turned round, loaded (once per file). As Omsi.exe builds a
    /// consist (0x70a174): towards the back of the train a vehicle goes on with its
    /// `[couple_back]`, or with its `[couple_front]` when it is itself turned round; the
    /// coupled one is turned round when the coupling's flag says so, against the one it
    /// hangs on; and a coupling back to the file it came from that turns nothing round is
    /// not followed. (Following `[couple_back]` whatever the way, the Berlin A3's unit -
    /// the S car and its K car turned round behind it, whose own `[couple_back]` names the
    /// S car again - went on S, K, S, K, S, none of them turned.)
    pub fn trailer_chain(&mut self, ty: &Arc<VehicleType>) -> Vec<(Arc<VehicleType>, bool)> {
        self.coupled_chain(ty, false, true)
    }

    /// See [`TrafficSim::trailer_chain`]: from `ty` (turned round: `rev`) towards the back of
    /// the train, or towards its front, the nearest first.
    pub fn coupled_chain(
        &mut self,
        ty: &Arc<VehicleType>,
        rev: bool,
        toward_back: bool,
    ) -> Vec<(Arc<VehicleType>, bool)> {
        let key = (ty.def.path.clone(), rev, toward_back);
        if let Some(chain) = self.coupled_chains.get(&key) {
            return chain.clone();
        }
        let mut out = Vec::new();
        let (mut lead, mut lead_rev) = (ty.clone(), rev);
        let mut seen = vec![lead.def.path.clone()];
        for _ in 0..MAX_COUPLED_PARTS {
            let Some((path, r)) = next_coupled(&lead.def, lead_rev, toward_back) else {
                break;
            };
            // a consist that comes round again ends here (see `chain_has_part`)
            if chain_has_part(&seen, &path) {
                break;
            }
            let root = self.root.clone();
            let t =
                self.trailer_types.entry(path.clone()).or_insert_with(
                    || match VehicleType::load_ai(&root, &path) {
                        Ok(t) => Some(Arc::new(t)),
                        Err(e) => {
                            log::warn!("trailer {}: {e}", path.display());
                            None
                        }
                    },
                );
            let Some(t) = t.clone() else { break };
            out.push((t.clone(), r));
            seen.push(path);
            lead = t;
            lead_rev = r;
        }
        self.coupled_chains.insert(key, out.clone());
        out
    }

    /// The track behind rail car `ci` as it has just been put on its lane: back along its
    /// lane and then `behind` (the lanes before it, nearest last), for its coupled cars.
    fn seed_rail_trail(&mut self, ci: usize, behind: &[usize]) {
        let c = &mut self.cars[ci];
        let net = &self.net;
        let odo = c.state.odometer as f64;
        let mut pts: Vec<(f64, DVec3)> = Vec::new();
        let (mut lane, mut s) = (c.state.lane, c.state.s);
        let mut back = behind.iter().rev();
        let mut d = 0.0f64;
        while d <= RAIL_TRAIL {
            pts.push((odo - d, net.lanes[lane].at(s.max(0.0)).0));
            s -= 1.0;
            if s < 0.0 {
                match back.next() {
                    Some(&l) => {
                        s += net.lanes[l].length();
                        lane = l;
                    }
                    None => break,
                }
            }
            d += 1.0;
        }
        c.rail_trail = pts.into_iter().rev().collect();
    }

    /// Would a vehicle of type `ty` with its origin at `pos`, heading `heading` (and its
    /// coupled parts, straight behind it) touch one that is already there - an AI vehicle,
    /// or one of `keep_clear`? Bodies are compared with half a metre to spare, not centres:
    /// an articulated bus reaches 6 m ahead of its origin and 12 m behind it, and one put
    /// down 9.3 m from the player's bus stood 1.8 m inside it.
    pub fn blocked(&mut self, ty: &Arc<VehicleType>, pos: DVec3, heading: f64) -> bool {
        let grown = |mut b: crate::collision::Obb| {
            b.half += glam::DVec2::splat(0.5);
            b
        };
        let mut bodies = vec![grown(crate::collision::Obb::from_box(
            ty.def.bounding_box.unwrap_or(DEFAULT_BOX),
            pos,
            crate::vehicle::body_heading(&ty.def, heading, false),
        ))];
        let (mut origin, mut lead, mut lead_rev) = (pos, ty.clone(), false);
        for (t, rev) in self.trailer_chain(ty) {
            let (back, front) = crate::vehicle::coupling_points(&lead, lead_rev, &t, rev);
            // each car stands along the consist's heading, turned round by its own
            // (absolute) orientation - never by the car in front of it
            let (center, car_heading) = crate::vehicle::coupling_placement(
                origin,
                heading,
                crate::vehicle::body_reversed(&lead.def, lead_rev),
                back.y,
                crate::vehicle::body_reversed(&t.def, rev),
                front.y,
            );
            bodies.push(grown(crate::collision::Obb::from_box(
                t.def.bounding_box.unwrap_or(DEFAULT_BOX),
                center,
                car_heading,
            )));
            origin = center;
            lead = t;
            lead_rev = rev;
        }
        self.touches(&bodies, pos)
    }

    /// Do `bodies` (around `pos`) touch an AI vehicle or one of `keep_clear`?
    pub fn touches(&self, bodies: &[crate::collision::Obb], pos: DVec3) -> bool {
        let reach = bodies
            .iter()
            .map(|b| (b.center - pos.truncate()).length() + b.half.length())
            .fold(0.0, f64::max)
            + 40.0;
        let touches = |o: &crate::collision::Obb| bodies.iter().any(|b| b.overlaps(o));
        self.keep_clear.iter().any(|o| touches(o))
            || self
                .cars
                .iter()
                .filter(|c| (c.vehicle.position - pos).length() < reach)
                .any(|c| vehicle_bodies(&c.vehicle).iter().any(|o| touches(o)))
    }
}
