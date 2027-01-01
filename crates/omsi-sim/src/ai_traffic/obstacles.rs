//! Bodies in a car's way: other cars by geometry, the player's bus, people on foot.

use super::*;

/// The player's box as `player_in_way` sees it is this much longer at each end (m).
pub const PLAYER_BOX_MARGIN: f32 = 0.5;
/// Somebody on foot more than this far above or below a car's way is not in it (m).
pub const PEOPLE_LEVEL: f64 = 2.5;

/// Another vehicle more than this far above or below a car's way (where the way passes it)
/// is not in it (m): the road under a bridge is some 4.5 m below the deck.
pub const BODY_LEVEL: f64 = 3.0;

/// Allow this much overlap when squeezing past a neighbouring lane (m).
const SWEEP_SLACK: f64 = 0.1;

/// What a manoeuvre's way keeps clear of what stands beside it (m, `ghost_blocked`).
pub const GHOST_CLEARANCE: f64 = 0.2;

/// How far ahead a car looks for other vehicles at least (m).
pub const LOOK_AHEAD: f32 = 70.0;
/// Metres of its way ahead on which a car counts as coming for those at a junction.
pub fn way_seen(speed: f32) -> f32 {
    LOOK_AHEAD + 30.0 + crate::traffic::fast_reach(speed)
}
/// ... and at most, when it is fast.
pub const LOOK_AHEAD_MAX: f32 = 150.0;

/// How far ahead a driver at `speed` watches for something standing in the way: far enough
/// to slow down gently for it. With a fixed 70 m a car at 50-65 km/h first saw the player's
/// bus standing (or a bus at its stop) so late that the following model braked at 4-5 m/s².
pub fn look_ahead(speed: f32) -> f32 {
    // (over 100 km/h that is too short to stop in)
    let max = LOOK_AHEAD_MAX + (speed - 100.0 / 3.6).max(0.0) * 16.0;
    (speed * speed / 3.0 + speed * 2.0 + 20.0).clamp(LOOK_AHEAD, max)
}

/// How far ahead a driver at `speed` watches for what does not move (a red light, the end of
/// the road).
pub fn stop_reach(speed: f32) -> f32 {
    look_ahead(speed).max(LOOK_AHEAD_MAX)
}

/// How far ahead of the player's bus centre a car looks for it (m): the bus's half length,
/// and where it will be in `horizon` seconds for a car whose way crosses the bus's. Not
/// for one going the same way (`way_dir` within 60 degrees of the bus's heading): with the
/// bus behind it, that stretch ahead of the bus reached over the car itself and it braked
/// for a bus that was only following it (#139).
pub fn player_reach_ahead(
    half_len: f32,
    speed: f32,
    horizon: f32,
    fwd: DVec2,
    way_dir: DVec2,
) -> f64 {
    let same_way = way_dir.length() > 0.5 && way_dir.normalize().dot(fwd) > 0.5;
    half_len as f64
        + if same_way {
            0.0
        } else {
            (speed.max(0.0) * horizon) as f64
        }
}

/// Seconds a car has stood behind one that waits to move over into its lane, and that one has
/// waited, before the car drives on (`TrafficSim::break_lead_pairs`).
const MOVE_OVER_PATIENCE: f32 = 8.0;

impl TrafficSim {
    /// Where car `i` has to stop for somebody on foot (the distance of its front from its
    /// origin, as the other stops): anybody standing in the strip it is about to sweep, or
    /// stepping into it by the time the car gets there. Only the zebras and signalled
    /// crossings used to count, and only for people strolling the footpaths, so a car
    /// drove at full speed through a passenger walking off a bus across the road, through
    /// somebody leaving a stop, or through anybody standing in the carriageway. A
    /// timetable bus ignores the people waiting at the kerb for it unless they stand well
    /// inside its path (it pulls up right beside them).
    pub fn people_stop(&self, i: usize, way: &[(usize, f32)]) -> Option<(f32, DVec2)> {
        if self.people.is_empty() {
            return None;
        }
        let car = &self.cars[i];
        let st = &car.state;
        let v = st.speed.max(0.0);
        // as far as the car needs to stop without a jolt, and never less than a car length
        let reach = (v * v / 5.0 + v + 6.0).clamp(8.0, 45.0);
        let origin = car.vehicle.position.truncate();
        let max_d = (st.front + reach) as f64 + 6.0;
        let max_d2 = max_d * max_d;
        thread_local! {
            static NEAR_PEOPLE: std::cell::RefCell<Vec<usize>> =
                const { std::cell::RefCell::new(Vec::new()) };
        }
        NEAR_PEOPLE.with_borrow_mut(|near| {
            near.clear();
            for (idx, (p, _, _)) in self.people.iter().enumerate() {
                if (p.truncate() - origin).length_squared() < max_d2 {
                    near.push(idx);
                }
            }
            if near.is_empty() {
                return None;
            }
            let from = st.front - 1.0;
            let mut first = true;
            for &(l, dl) in way {
                let lane = &self.net.lanes[l];
                let len = lane.length();
                let mut s = (from - dl).max(0.0);
                while s <= len {
                    let d = dl + s;
                    if d > st.front + reach {
                        return None;
                    }
                    let (q, h) = lane.at(s);
                    let (s_hr, c_hr) = (h as f64).to_radians().sin_cos();
                    let right = DVec2::new(c_hr, -s_hr);
                    let fwd = DVec2::new(s_hr, c_hr);
                    // the car's own offset from the lane counts on the lane it is on
                    let lat = if first { st.lateral as f64 } else { 0.0 };
                    let c = q.truncate() + right * lat;
                    // when the car's front gets here, at most two seconds on
                    let t = (((d - st.front).max(0.0)) / v.max(1.0)).min(2.0) as f64;
                    for &idx in near.iter() {
                        let (p, pv, waiting) = &self.people[idx];
                        // on the same level only: somebody on a footbridge over the road, in a
                        // subway under it or on a platform above it is in nobody's way here (a
                        // car would stand in front of nothing anybody could see)
                        if (p.z - q.z).abs() > PEOPLE_LEVEL {
                            continue;
                        }
                        let half = if *waiting && car.is_bus() {
                            car.half_width as f64 - 0.3
                        } else {
                            car.half_width as f64 + 0.3
                        };
                        for at in [p.truncate(), p.truncate() + *pv * t] {
                            let rel = at - c;
                            if rel.dot(fwd).abs() <= 0.55 && rel.dot(right).abs() < half {
                                return Some((d - 1.5, p.truncate()));
                            }
                        }
                    }
                    s += 1.0;
                }
                first = false;
            }
            None
        })
    }

    pub(super) fn same_motorway_joint(&self, a: usize, b: usize) -> bool {
        a != b
            && self.fast_joint(a, b)
            && self.net.alongside(a, b)
            && self.net.lanes[a]
                .next
                .iter()
                .any(|n| self.net.lanes[b].next.contains(n))
    }

    /// Two cars that have each other for their lead - a car that ended up in a bus's body,
    /// each finding the other in its way - wait for each other for good. The one further
    /// along the road (across lane boundaries too) stops taking the other for
    /// its lead for a few seconds and drives off.
    pub fn break_lead_pairs(&mut self) {
        if self.index_of.len() != self.cars.len() {
            self.index_of.clear();
            self.index_of
                .extend(self.cars.iter().enumerate().map(|(k, c)| (c.id, k)));
        }
        let mut pairs: Vec<(usize, u64)> = Vec::new();
        for (a, c) in self.cars.iter().enumerate() {
            let Some(bid) = c.lead_car else { continue };
            let Some(&b) = self.index_of.get(&bid) else {
                continue;
            };
            if b <= a || self.cars[b].lead_car != Some(c.id) {
                continue;
            }
            let (sa, sb) = (&self.cars[a].state, &self.cars[b].state);
            let a_goes = if sa.lane == sb.lane {
                sa.s > sb.s
            } else if self.same_motorway_joint(sa.lane, sb.lane) {
                // On a slip road the two cars may be side by side for several seconds.
                // Use the same stable tie-break as the motorway merge.
                c.id < bid
            } else if sa.upcoming().any(|l| l == sb.lane) {
                false
            } else if sb.upcoming().any(|l| l == sa.lane) {
                true
            } else {
                // On converging lanes the bus behind may reach past the other
                // car's rear. Release the one ahead, still checking both bodies.
                let a = car_foot(c, 0.);
                let b = car_foot(&self.cars[b], 0.);
                let along = (a.center - b.center).dot(a.fwd + b.fwd);
                if a.fwd.dot(b.fwd) > 0. && along != 0. {
                    along > 0.
                } else {
                    c.id < bid
                }
            };
            let (go, other) = if a_goes { (a, bid) } else { (b, c.id) };
            pairs.push((go, other));
        }
        for (go, other) in pairs {
            if self.cars[go]
                .ignore_lead
                .is_some_and(|(id, until)| id == other && until > self.time as f64)
            {
                continue;
            }
            if omsi_cfg::flags::OMSI_DEBUG_STUCK.is_set() {
                log::info!(
                    "t={:.1}: cars {} and {} each waited for the other: {} drives off",
                    self.time,
                    self.cars[go].id,
                    other,
                    self.cars[go].id
                );
            }
            self.cars[go].ignore_lead = Some((other, self.time as f64 + 5.0));
        }
        // The same wait with only one side taking the other for its lead: a car waiting
        // beside a queue for a gap to move over into its lane (a bus whose route shifts a
        // lane, a lane that closes) while the car it waits for stands behind it for good,
        // because it takes the one moving over for its lead - even at a green light. The
        // one that stands drives on (up to the line, the gap) and the other can move over.
        for b in 0..self.cars.len() {
            let c = &self.cars[b];
            let Some(&a) = c.lead_car.and_then(|id| self.index_of.get(&id)) else {
                continue;
            };
            let wait = &self.cars[a].sideways;
            let waits_for_this_lane = wait
                .waiting
                .is_some_and(|(lane, at)| lane == c.state.lane && self.time - at < 0.5);
            if c.state.speed.abs() < 0.3
                && c.stopped > MOVE_OVER_PATIENCE
                && wait.signalled > MOVE_OVER_PATIENCE
                && waits_for_this_lane
                && c.ignore_lead
                    .is_none_or(|(_, until)| until < self.time as f64)
            {
                if omsi_cfg::flags::OMSI_DEBUG_STUCK.is_set() {
                    log::info!(
                        "t={:.1}: car {} stands behind car {}, which waits to move over into its lane ({:.0} s): it drives on",
                        self.time,
                        c.id,
                        self.cars[a].id,
                        wait.signalled
                    );
                }
                let other = self.cars[a].id;
                self.cars[b].ignore_lead = Some((other, self.time as f64 + 5.0));
            }
        }
    }

    /// The footprints of all AI vehicles, rear sections and trailers included.
    pub fn footprints(&self) -> Vec<Footprint> {
        let mut out = Vec::with_capacity(self.cars.len() + 8);
        for (i, c) in self.cars.iter().enumerate() {
            let st = &c.state;
            let h = c.vehicle.heading.to_radians();
            let (fwd, right) = (DVec2::new(h.sin(), h.cos()), DVec2::new(h.cos(), -h.sin()));
            let center = c.vehicle.position.truncate() + fwd * ((st.front - st.rear) * 0.5) as f64;
            out.push(Footprint {
                car: i,
                center,
                fwd,
                right,
                half_len: ((st.front + st.rear) * 0.5) as f64,
                half_w: c.half_width as f64,
                speed: st.signed_speed(),
                z: c.vehicle.position.z,
            });
            for t in &c.vehicle.trailers {
                if let Some(bb) = t.ty.def.bounding_box {
                    out.push(Footprint::from_obb(
                        i,
                        &crate::collision::Obb::from_box(bb, t.position, t.body_heading()),
                        st.signed_speed(),
                    ));
                }
            }
        }
        out
    }

    /// May a vehicle of `ty` be put on the road at `pos` facing `heading` (deg)? Not onto
    /// (or right up against) another vehicle or the player's: a timetable bus used to be
    /// checked only for a vehicle origin within 9 m, and a layover bus appeared inside the
    /// articulated bus waiting at the same stand.
    pub fn spawn_clear(&self, ty: &VehicleType, pos: DVec3, heading: f64) -> bool {
        let (front, rear, half_w) = extents(ty, 12.0);
        let h = heading.to_radians();
        let (fwd, right) = (DVec2::new(h.sin(), h.cos()), DVec2::new(h.cos(), -h.sin()));
        let me = Footprint {
            car: usize::MAX,
            center: pos.truncate() + fwd * ((front - rear) * 0.5) as f64,
            fwd,
            right,
            half_len: ((front + rear) * 0.5) as f64,
            half_w: half_w as f64,
            speed: 0.0,
            z: pos.z,
        };
        if self.footprints().iter().any(|f| {
            (f.center - me.center).length() < f.half_len + me.half_len + 5.0
                && (f.z - me.z).abs() < 4.0
                && f.overlaps(&me, 1.0)
        }) {
            return false;
        }
        // nor just in front of a car driving up to that place (it would have to stop hard)
        let in_front = self.cars.iter().any(|c| {
            let rel = pos - c.vehicle.position;
            let h = c.vehicle.heading.to_radians();
            let (along, across) = (
                rel.x * h.sin() + rel.y * h.cos(),
                (rel.x * h.cos() - rel.y * h.sin()).abs(),
            );
            let v = c.state.speed;
            along > 0.0
                && along
                    < (c.state.front + rear + 15.0 + v * v / (2.0 * c.state.decel.max(1.0)) * 1.5)
                        as f64
                && across < 3.0
                && (rel.z).abs() < 4.0
        });
        if in_front {
            return false;
        }
        match self.player {
            Some((c, ph, hl, hw, _)) => {
                let h = ph.to_radians();
                let p = Footprint {
                    car: usize::MAX,
                    center: c.truncate(),
                    fwd: DVec2::new(h.sin(), h.cos()),
                    right: DVec2::new(h.cos(), -h.sin()),
                    half_len: hl as f64,
                    half_w: hw as f64,
                    speed: 0.0,
                    z: c.z,
                };
                (p.z - me.z).abs() > 4.0 || !p.overlaps(&me, 1.5)
            }
            None => true,
        }
    }

    /// A bus on the inside of a bend must wait for the rear section
    /// outside it to cut in. The trailer can reach the front corner
    /// without ever covering the lane beyond the bumper.
    fn trailer_in_bend(&self, car: &AiCar, other: &AiCar, look: f32) -> Option<f32> {
        let (st, lead) = (&car.state, &other.state);
        if other.vehicle.trailers.is_empty()
            || !other.is_bus()
            || other.is_rail()
            || lead.speed < 0.05
            || st.lane == lead.lane
            || st.upcoming().any(|l| l == lead.lane)
        {
            return None;
        }
        let (a, b) = (car_foot(car, 0.0), car_foot(other, 0.0));
        let delta = b.center - a.center;
        if (a.z - b.z).abs() > BODY_LEVEL
            || a.fwd.dot(b.fwd) <= 0.0
            || delta.dot(a.fwd + b.fwd) <= 0.0
            || delta.length() > f64::from(st.front + look + other.tail)
        {
            return None;
        }
        let (shape, mut poses) = scenery::Shape::of(
            &other.vehicle,
            (lead.front, lead.rear, other.half_width),
            other.body.position.z,
        );
        let path = lead.way(&self.net);
        let mut sweep = Vec::new();
        // Only the distance until the rear clears the leading bus's current position.
        const STEP: f32 = 0.5;
        other.body.predict(
            &|d| path.point(d),
            lead.speed,
            STEP,
            other.tail,
            &mut |_, body| {
                let at = body.position.truncate();
                shape.follow(at, body.heading, &mut poses);
                let boxes = shape.boxes(at, body.heading, body.position.z, &poses);
                sweep.extend(boxes.iter().skip(1).map(|b| Footprint::from_obb(0, b, 0.0)));
                false
            },
        );
        let path = st.way(&self.net);
        let mut gap = None;
        car.body
            .predict(&|d| path.point(d), st.speed, STEP, look, &mut |d, body| {
                let nose = car_foot_at(car, body.position, body.heading, 0.0);
                if sweep.iter().any(|part| nose.overlaps(part, 0.0)) {
                    gap = Some((d - STEP).max(0.0));
                    return true;
                }
                false
            });
        gap
    }

    /// A bus's front corner can swing past the lane edge. Check the steering
    /// path against stopped vehicles, including a driver about to stop whose
    /// current speed would otherwise carry it clear of the turn.
    fn stopped_in_bend(
        &self,
        car: &AiCar,
        near: &[&Footprint],
        path: &crate::traffic::Way<'_>,
        look: f32,
    ) -> Option<(Lead, usize)> {
        if car.is_rail() {
            return None;
        }
        let now = car_foot(car, 0.0);
        // Keep the common single obstacle on the stack. Only allocate
        // when several vehicles can block this turn in the same tick.
        let mut first = None;
        let mut more = Vec::new();
        for &&f in near {
            let other = &self.cars[f.car];
            if !(car.is_bus() || other.is_bus())
                || (f.center - now.center).dot(now.fwd) <= 0.0
                || now.overlaps(&f, 0.0)
            {
                continue;
            }
            let mut at_rest = f;
            if f.speed.abs() >= 0.5 {
                // Only extrapolate a short, straight stop. A driver still
                // crossing the junction is handled by the moving-body test.
                let brake = -other.state.acc;
                if f.speed < 0.0
                    || brake <= 0.0
                    || f.speed > 1.5 * brake
                    || now.fwd.dot(f.fwd) >= 0.0
                    || self.net.lanes[other.state.lane].turn != 0
                {
                    continue;
                }
                at_rest.center += f.fwd * f64::from(f.speed * f.speed / (2.0 * brake));
            }
            if first.is_none() {
                // Check the actual path, including unmarked arcs and bends on
                // the next lane. On a straight the ordinary sweep is enough.
                let start = path.point(0.0).truncate();
                let chord = path.point(look).truncate() - start;
                let samples = (look / 2.0).ceil() as usize;
                let tolerance = SWEEP_SLACK * chord.length();
                if tolerance > 0.0
                    && (1..samples).all(|i| {
                        let offset = path.point(2.0 * i as f32).truncate() - start;
                        chord.perp_dot(offset).abs() <= tolerance
                    })
                {
                    return None;
                }
                first = Some(at_rest);
            } else {
                more.push(at_rest);
            }
        }
        let first = first?;
        let mut block = None;
        let mut previous = 0.0;
        car.body.predict(
            &|d| path.point(d),
            car.state.speed,
            0.5,
            look,
            &mut |d, body| {
                let nose = car_foot_at(car, body.position, body.heading, 0.0);
                let z = path.point(d).z;
                // Both footprints shrink by 5 cm, matching the 10 cm straight clearance.
                if let Some(f) = std::iter::once(&first)
                    .chain(&more)
                    .find(|f| (f.z - z).abs() <= BODY_LEVEL && nose.overlaps(f, -SWEEP_SLACK / 2.0))
                {
                    block = Some((
                        Lead {
                            gap: previous,
                            ..Lead::default()
                        },
                        f.car,
                    ));
                    return true;
                }
                previous = d;
                false
            },
        );
        block
    }

    /// Another AI vehicle's body in car `i`'s way where the lanes do not show it: a bus
    /// standing in its bay across a turning path, a car stopped half inside a junction, the
    /// rear section of an articulated bus still swinging round, a car cutting in. The way
    /// ahead is swept with the car's width against every footprint near it (the lanes alone
    /// let a car turn right into the side of a bus that stood 1.7 m out in its bay).
    /// Two vehicles that each stand in the other's way are sorted out by `geo_prev`: the one
    /// with the higher id goes, the other waits.
    pub fn body_in_way(
        &self,
        i: usize,
        feet: &super::foot_grid::Feet,
        by_lane: &HashMap<usize, Vec<(usize, f32, f32, bool)>>,
    ) -> Option<(Lead, usize)> {
        let car = &self.cars[i];
        let st = &car.state;
        if self.net.lanes[st.lane].kind == LaneKind::Air {
            return None;
        }
        let pos = car.vehicle.position.truncate();
        let z = car.vehicle.position.z;
        let look = (st.speed * st.speed / (2.0 * st.decel.max(1.0)) + st.speed * 2.0 + 12.0)
            .clamp(12.0, LOOK_AHEAD);
        let reach = st.front + look;
        // what the car is pulling out round does not stop it
        let rounding: Vec<usize> = if car.passing.map(|p| !p.aborted).unwrap_or(false)
            || st.change.map(|c| c.bypass).unwrap_or(false)
        {
            by_lane
                .get(&st.lane)
                .map(|v| {
                    v.iter()
                        .filter(|e| self.cars[e.0].state.speed < 0.5)
                        .map(|e| e.0)
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let me = car.id;
        let (waiting, near): (Vec<&Footprint>, Vec<&Footprint>) = feet
            .near(pos, reach as f64 + 2.0)
            .filter(|f| {
                f.car != i && !rounding.contains(&f.car) && (f.z - z).abs() < BODY_LEVEL + 6.0
            })
            .filter(|f| (f.center - pos).length() < reach as f64 + f.half_len + f.half_w + 2.0)
            .partition(|f| {
                let o = &self.cars[f.car];
                // it waits for this car already: the higher id goes - but never into it: a
                // body within reach of the bumper stops the car whoever waits for whom (a car
                // drove straight into the side of a bus that stood waiting for it)
                self.geo_prev.get(f.car).copied().flatten() == Some(me)
                    && me > o.id
                    && !f.overlaps(&car_foot(car, 1.5), 0.0)
            });
        if near.is_empty() && waiting.is_empty() {
            return None;
        }
        let room = 1.5 + st.speed + st.speed * st.speed / (2.0 * st.decel.max(1.0));
        let way = st.way(&self.net);
        let mut swept = self.stopped_in_bend(car, &near, &way, look);
        // A turn can put a front corner in the path of through traffic
        // before either centre line reaches the crossing. Recheck each
        // step as the two headings change.
        // The oncoming driver already yields to an articulated vehicle's
        // predicted sweep. Do not make the articulated vehicle yield back.
        if st.speed > 0.5
            && matches!(self.net.lanes[st.lane].turn, 1 | 2)
            && !car.is_rail()
            && car.vehicle.trailers.is_empty()
        {
            let now = car_foot(car, 0.0);
            for &f in &near {
                if f.speed <= 0.0
                    || (f.z - now.z).abs() > BODY_LEVEL
                    || (f.center - now.center).dot(now.fwd) <= 0.0
                    || now.fwd.dot(f.fwd) > 0.5
                    || self.net.lanes[self.cars[f.car].state.lane].turn != 0
                {
                    continue;
                }
                if let Some(t) = now.contact_in(f, 1.5) {
                    // A stop line beyond this conflict still lets the car reach us.
                    // Both line distances are measured from the vehicle origin.
                    let other = &self.cars[f.car];
                    let travel = f.speed * t as f32;
                    let short = |at: f32| at - other.state.front < travel;
                    if (other.yielding && other.wait_at.is_some_and(short))
                        || (other.light_hold && other.light_at.is_some_and(short))
                        || (other.state.acc < 0.0
                            && travel > f.speed * f.speed / (-2.0 * other.state.acc))
                    {
                        continue;
                    }
                    let gap = st.speed * t as f32;
                    if swept.is_none_or(|(lead, _)| gap < lead.gap) {
                        swept = Some((
                            Lead {
                                gap,
                                ..Lead::default()
                            },
                            f.car,
                        ));
                    }
                }
            }
        }
        if car.is_bus() && !car.is_rail() {
            // The grid returns each vehicle's sections together.
            let mut last = None;
            for f in &near {
                if last == Some(f.car) {
                    continue;
                }
                last = Some(f.car);
                if let Some(gap) = self.trailer_in_bend(car, &self.cars[f.car], look)
                    && swept.is_none_or(|(l, _)| gap < l.gap)
                {
                    swept = Some((
                        Lead {
                            gap,
                            ..Lead::default()
                        },
                        f.car,
                    ));
                }
            }
        }
        let hw = car.half_width as f64;
        let mut d = st.front + 0.2;
        let mut p3 = way.point(d);
        while d <= reach {
            if swept.is_some_and(|(l, _)| l.gap <= d - st.front) {
                return swept;
            }
            // (finer close by, where the gap matters)
            let step = if d < st.front + 20.0 { 0.75 } else { 1.5 };
            let q3 = way.point(d + step);
            let (p, q) = (p3.truncate(), q3.truncate());
            let dir = (q - p).normalize_or_zero();
            let across = DVec2::new(dir.y, -dir.x);
            let near = near.iter().map(|f| (f, false));
            for (f, waits) in near.chain(waiting.iter().map(|f| (f, true))) {
                // on the level of the way there, not of the car now: by the car's own
                // height a car on a bridge counted as in the way of one on the ramp down to
                // the road under it (they differed by under 4 m until right below it)
                if (f.z - p3.z).abs() > BODY_LEVEL {
                    continue;
                }
                let rel = p - f.center;
                // the footprint grown by this car's half width across its way, less a
                // little so that a car on the lane beside does not count (10 cm: at 20 cm
                // the corners of two bodies at a shallow merge ran a hand's breadth into
                // each other, the sampled centre line never quite inside the grown box)
                let gx = f.half_w + hw * across.dot(f.right).abs() - SWEEP_SLACK;
                let gy = f.half_len + hw * across.dot(f.fwd).abs() - SWEEP_SLACK;
                if rel.dot(f.right).abs() <= gx && rel.dot(f.fwd).abs() <= gy {
                    let along = f.fwd.dot(dir) as f32 * f.speed;
                    let mut gap = (d - st.front).max(0.0);
                    // (head-on, each has only its share of the room between them)
                    let head_on = f.fwd.dot(dir) < -0.8 && rel.dot(f.right).abs() <= gx * 0.8;
                    if head_on && along < -0.1 {
                        gap *= st.speed / (st.speed - along);
                    }
                    if waits && !(head_on && gap <= room) {
                        continue;
                    }
                    let along = along.max(0.0);
                    let acc = if along > 0.1 {
                        self.cars[f.car].state.acc
                    } else {
                        0.0
                    };
                    return Some((
                        Lead {
                            gap,
                            speed: along,
                            acc,
                        },
                        f.car,
                    ));
                }
            }
            p3 = q3;
            d += step;
        }
        swept
    }

    /// Would car `i`, driven along `way(d)` (the point of its origin `d` metres on, for d
    /// in 0..`len`), run into anything there: the body of a vehicle standing (or of one
    /// moving that would still be in the way within the first second), the player's or a
    /// LAN player's vehicle standing, the boxes `extra` (parked cars), somebody on foot,
    /// the scenery (`scenery_blocks`)? In every place the body is the whole rectangle,
    /// turned as the car will be turned there - along the line from where its rear axle
    /// will be - so the corner that swings out of an S-bend counts, not the middle of its
    /// way only. What touches the car where it stands now is not the manoeuvre's doing and
    /// is left out, as is `skip`: what it pulls out round (its own steering is measured
    /// against that, `AiBody::sweep_clearance`; `usize::MAX` the player's bus), the cars
    /// ahead in its own lane that it follows anyway. Moving vehicles further on are the
    /// lane's gaps' business (`can_merge`, `oncoming_block`).
    /// The places looked at are `step` m apart (the scenery's every second one).
    /// Returns what is in the way.
    pub fn ghost_blocked(
        &self,
        i: usize,
        way: &dyn Fn(f32) -> DVec3,
        (len, step): (f32, f32),
        feet: &super::foot_grid::Feet,
        skip: &[usize],
        extra: &[Obb],
    ) -> Option<String> {
        let car = &self.cars[i];
        let st = &car.state;
        let (front, rear, hw) = (st.front as f64, st.rear as f64, car.half_width as f64);
        let height = car
            .vehicle
            .ty
            .def
            .bounding_box
            .map(|b| b[2] as f64)
            .filter(|h| *h > 0.5)
            .unwrap_or(1.5);
        let pivot = (st.rear * 0.6).clamp(1.0, 3.0);
        let h = car.vehicle.heading.to_radians();
        let heading_fwd = DVec2::new(h.sin(), h.cos());
        let ghost = |d: f32| -> Footprint {
            let p = way(d);
            let fwd = (p - way(d - pivot)).truncate().normalize_or_zero();
            let fwd = if fwd == DVec2::ZERO { heading_fwd } else { fwd };
            Footprint {
                car: usize::MAX,
                center: p.truncate() + fwd * ((front - rear) * 0.5),
                fwd,
                right: DVec2::new(fwd.y, -fwd.x),
                half_len: (front + rear) * 0.5,
                half_w: hw,
                speed: 0.0,
                z: p.z,
            }
        };
        let pos = car.vehicle.position.truncate();
        let reach = len as f64 + front + 10.0;
        let start = ghost(0.0);
        let margin = GHOST_CLEARANCE * 0.5;
        let bodies: Vec<&Footprint> = feet
            .near(pos, reach)
            .filter(|f| {
                f.car != i
                    && !skip.contains(&f.car)
                    && (f.center - pos).length() < reach + f.half_len + f.half_w
            })
            .filter(|f| !start.overlaps(f, 0.0))
            .collect();
        let players: Vec<Footprint> = if skip.contains(&usize::MAX) {
            Vec::new()
        } else {
            self.player
                .iter()
                .chain(self.others_now.iter())
                .filter(|p| p.4.abs() < 0.5 && (p.0.truncate() - pos).length() < reach + p.2 as f64)
                .map(|&(c, ph, hl, phw, _)| {
                    let hr = ph.to_radians();
                    Footprint {
                        car: usize::MAX,
                        center: c.truncate(),
                        fwd: DVec2::new(hr.sin(), hr.cos()),
                        right: DVec2::new(hr.cos(), -hr.sin()),
                        half_len: hl as f64,
                        half_w: phw as f64,
                        speed: 0.0,
                        z: c.z,
                    }
                })
                .filter(|f| !start.overlaps(f, 0.0))
                .collect()
        };
        let parked: Vec<Footprint> = extra
            .iter()
            .map(|b| Footprint::from_obb(usize::MAX, b, 0.0))
            .filter(|f| !start.overlaps(f, 0.0))
            .collect();
        let people: Vec<&(DVec3, DVec2, bool)> = self
            .people
            .iter()
            .filter(|(p, _, _)| (p.truncate() - pos).length() < reach + 3.0)
            .collect();
        let v = st.speed.max(3.0);
        let mut k = 0usize;
        loop {
            let d = k as f32 * step;
            // (a hair over: the last of steps that divide `len` counts)
            if d > len + step * 1e-3 {
                break;
            }
            let g = ghost(d);
            let t = d / v;
            for f in &bodies {
                if (f.z - g.z).abs() > BODY_LEVEL {
                    continue;
                }
                let mut at = **f;
                if f.speed.abs() > 0.5 {
                    if t > 1.0 {
                        continue;
                    }
                    at.center += f.fwd * (f.speed * t) as f64;
                }
                if g.overlaps(&at, margin) {
                    return Some(format!(
                        "the body of car {} {d:.1} m on",
                        self.cars[f.car].id
                    ));
                }
            }
            if let Some(f) = players
                .iter()
                .find(|f| (f.z - g.z).abs() < 4.0 && g.overlaps(f, margin))
            {
                return Some(format!(
                    "a player's vehicle at ({:.1}, {:.1})",
                    f.center.x, f.center.y
                ));
            }
            if parked.iter().any(|f| g.overlaps(f, margin)) {
                return Some(format!("a parked car {d:.1} m on"));
            }
            for (p, pv, _) in &people {
                if (p.z - g.z).abs() > PEOPLE_LEVEL {
                    continue;
                }
                let rel = p.truncate() + *pv * t.min(2.0) as f64 - g.center;
                if rel.dot(g.fwd).abs() <= g.half_len + 0.3
                    && rel.dot(g.right).abs() <= g.half_w + 0.3
                {
                    return Some(format!("somebody on foot {d:.1} m on"));
                }
            }
            if k.is_multiple_of(2) {
                let p = way(d);
                let mut b = Obb::vehicle(
                    p.truncate(),
                    g.fwd.x.atan2(g.fwd.y).to_degrees(),
                    front,
                    rear,
                    hw,
                );
                b.z0 = p.z + 0.15;
                b.z1 = p.z + height;
                if self.scenery_blocks(&b) {
                    return Some(format!("the scenery {d:.1} m on"));
                }
            }
            k += 1;
        }
        None
    }

    /// Does the box (with its heights) touch the scenery: the map's objects with a
    /// collision box or mesh? Asked through `scenery_probe` where the game has set one,
    /// else in the player's collision world (`occluders`); without either, no.
    pub fn scenery_blocks(&self, b: &Obb) -> bool {
        match (&self.scenery_probe, &self.occluders) {
            (Some(probe), _) => probe(b),
            (None, Some(world)) => world.hit(b).is_some(),
            _ => false,
        }
    }

    /// Where the player's vehicle is in car `i`'s way: the gap to it and how fast it moves
    /// along that way. The bus's box is stretched along its motion for the next second and
    /// a half, so a bus pulling out of a stop, turning across or reversing is seen before
    /// it is in the lane - the lanes alone saw it only once it stood in them.
    pub fn player_in_way(&self, i: usize, player: &PlayerBox) -> Option<Lead> {
        let car = &self.cars[i];
        let reach = stop_reach(car.state.speed);
        if (car.vehicle.position - player.0).length() > reach as f64 + 30.0 {
            return None;
        }
        self.player_on_way(&car.state, car.half_width, player, 0.0)
    }

    /// The player's bus standing (or just starting) at a stop with its indicator out
    /// towards the traffic: a car coming up behind it in the lane beside lets it out - it
    /// stops before the room the bus pulls out into (the bus's box grown by 2.5 m towards
    /// the road), as OMSI's traffic lets a bus leave its stop. Only a car going the bus's
    /// way that can still stop comfortably: one already beside the bus, or too close to
    /// stop, drives on. The gap from the car's front, or None.
    pub fn letting_out(&self, i: usize, player: &PlayerBox) -> Option<f32> {
        let car = &self.cars[i];
        let st = &car.state;
        let (centre, heading, half_len, _, speed) = *player;
        let stop_key = ((centre.x / 25.0).floor() as i64 as u64).rotate_left(17)
            ^ (centre.y / 25.0).floor() as i64 as u64;
        if car.bus.is_none()
            && self.net.lanes[st.lane].kind == LaneKind::Street
            && random::event(
                car.seed,
                0x5949_454c_445f_4f55 ^ stop_key,
                self.recklessness * 0.2,
            )
        {
            return None;
        }
        // (a bus that indicates and stays for long is not waited for: it is passed)
        if self.player_signal_age > 1.0
            || speed.abs() > 3.0
            || (self.player_signalling > 20.0 && speed.abs() < 0.3)
            || (car.vehicle.position - centre).length() > 120.0
        {
            return None;
        }
        let h = heading.to_radians();
        let fwd = DVec2::new(h.sin(), h.cos());
        let way_dir = (st.way_point(&self.net, 3.0) - st.way_point(&self.net, 0.0)).truncate();
        if way_dir.length() < 0.5 || way_dir.normalize().dot(fwd) < 0.8 {
            return None;
        }
        // (behind the bus: a car passing it already, or past it, is not held)
        let rel = (car.vehicle.position - centre).truncate();
        if rel.dot(fwd) > -(half_len as f64) - st.front as f64 {
            return None;
        }
        let l = self.player_on_way(st, car.half_width, player, 2.5)?;
        let comfortable = st.speed * st.speed / (2.0 * st.decel.max(1.0));
        (l.gap > 0.5 && l.gap >= comfortable).then_some(l.gap)
    }

    /// `player_in_way` for a car of half width `half_width` on the way `st` lays out (also a
    /// way it only considers taking).
    /// `widen`: the box grown by this much (m) towards the traffic (the left, or the right
    /// on a left-hand-traffic map).
    pub fn player_on_way(
        &self,
        st: &AiState,
        half_width: f32,
        player: &PlayerBox,
        widen: f64,
    ) -> Option<Lead> {
        let (centre, heading, half_len, half_w, speed) = *player;
        let h = heading.to_radians();
        let fwd = DVec2::new(h.sin(), h.cos());
        let right = DVec2::new(h.cos(), -h.sin());
        let out = if self.net.left_hand { 1.0 } else { -1.0 };
        let (bus, touching) = (centre, (half_w + half_width) as f64);
        let centre = centre + (right * (out * widen * 0.5)).extend(0.0);
        let half_w = half_w + (widen * 0.5) as f32;
        let way = st.way(&self.net);
        let own = player.0 == self.player.map_or(DVec3::NAN, |p| p.0);
        let horizon = if self.player_priority {
            5.0
        } else if own && self.player_waving() {
            0.3
        } else {
            1.5
        };
        let way_dir = (way.point(3.0) - way.point(0.0)).truncate();
        let mut ahead = player_reach_ahead(half_len, speed, horizon, fwd, way_dir);
        let behind = half_len as f64 + ((-speed).max(0.0) * horizon) as f64;
        let wide = (half_w + half_width + 0.35) as f64;
        let margin = PLAYER_BOX_MARGIN as f64;
        // (the player's own bus bends its reach along its turn; a LAN player's goes straight)
        let turn = if own { self.player_turn } else { 0.0 };
        let body = half_len as f64 + margin;
        // (a car in that stretch already, turning off ahead of the bus, is followed by it)
        if way_dir.normalize_or_zero().dot(fwd) > -0.5
            && in_player_sweep(
                way.point(0.0),
                centre,
                fwd,
                right,
                wide,
                body,
                ahead + margin,
                -body,
                turn,
            )
        {
            ahead = half_len as f64;
        }
        let own_way = std::cell::OnceCell::new();
        let inside = |d: f32| {
            let p = way.point(d);
            in_player_box(p, bus, fwd, right, touching, body, body)
                || in_player_sweep(
                    p,
                    centre,
                    fwd,
                    right,
                    wide,
                    body,
                    ahead + margin,
                    behind + margin,
                    turn,
                ) && !(widen == 0.0
                    && speed > 0.0
                    && meets_beside(
                        &self.net,
                        own_way.get_or_init(|| {
                            let turn = own.then_some(self.player_turn);
                            way_kept(&self.net, player, ahead as f32 + 10.0, turn)
                        }),
                        p,
                        (way.point(d + 1.0) - p).truncate().normalize_or_zero(),
                        touching,
                    ))
        };
        let look = (st.speed * st.speed / (2.0 * st.decel) + st.speed * 2.0 + 15.0)
            .clamp(15.0, look_ahead(st.speed));
        let mut d = 0.0f32;
        let mut step = 1.5f32;
        while d <= st.front + look {
            if inside(d.max(0.0)) {
                // where between the samples the way enters the box: the gap to a standing bus
                // used to come in steps of a metre and a half (and up to that much too long,
                // so that cars stopped closer than they meant to)
                let (mut lo, mut hi) = ((d - step).max(0.0), d);
                if d > 0.0 {
                    for _ in 0..5 {
                        let mid = 0.5 * (lo + hi);
                        if inside(mid) {
                            hi = mid;
                        } else {
                            lo = mid;
                        }
                    }
                }
                let q = way.point(hi + 1.0);
                let dir = (q - way.point(hi)).truncate().normalize_or_zero();
                let along = (fwd.dot(dir) as f32 * speed).max(0.0);
                return Some(Lead {
                    gap: (hi - st.front).max(0.0),
                    speed: along,
                    acc: 0.0,
                });
            }
            // (coarser far off: the entry is found by halving anyway)
            step = if d < st.front + 30.0 { 1.5 } else { 3.0 };
            d += step;
        }
        None
    }
}

/// The road a vehicle keeps to: its lanes from the one it is on up to the next junction, how
/// far beside that lane it drives, and how much tighter than the lane it turns (1/m, positive
/// to the right, 0 within what a driver corrects).
pub struct WayKept {
    lanes: Vec<usize>,
    off: f64,
    swerve: f64,
}

/// The way `b` keeps to for `reach` metres (lanes of splines only), turning by `turn` where
/// that is known. None when it is leaving the lane, or in a junction.
pub fn way_kept(net: &Network, b: &PlayerBox, reach: f32, turn: Option<f64>) -> Option<WayKept> {
    let (lane, s, off) = net.lane_along(b.0, b.1, LaneKind::Street, 1.5, 10.0)?;
    let road = |l: usize| net.lanes[l].source == 1 && net.lanes[l].kind == LaneKind::Street;
    if !road(lane) {
        return None;
    }
    let mut lanes = vec![lane];
    let mut left = reach - (net.lanes[lane].length() - s);
    while left > 0.0 {
        match net.lanes[lanes[lanes.len() - 1]].next[..] {
            [n] if road(n) && !lanes.contains(&n) => {
                lanes.push(n);
                left -= net.lanes[n].length();
            }
            _ => break,
        }
    }
    let swerve = turn.map_or(0.0, |turn| {
        let before = net.prev.get(lane).into_iter().flatten().find(|&&p| road(p));
        let heading = |d: f32| {
            let (mut l, mut d) = (lane, s + d);
            match before {
                Some(&p) if d < 0.0 => (l, d) = (p, d + net.lanes[p].length()),
                _ => {
                    for &next in &lanes[1..] {
                        if d <= net.lanes[l].length() {
                            break;
                        }
                        d -= net.lanes[l].length();
                        l = next;
                    }
                }
            }
            net.lanes[l].at(d.max(0.0)).1 as f64
        };
        // (a driver turns a little before the bend does, and out of it a little after)
        let bends = [-15.0, -10.0, -5.0, 0.0, 5.0].map(|d| {
            let by = heading(d + 10.0) - heading(d);
            ((by + 540.0).rem_euclid(360.0) - 180.0).to_radians() / 10.0
        });
        let least = bends.into_iter().fold(f64::MAX, f64::min) - CORRECTS;
        let most = bends.into_iter().fold(f64::MIN, f64::max) + CORRECTS;
        turn - turn.clamp(least, most)
    });
    Some(WayKept { lanes, off, swerve })
}

/// How much tighter than its lane (1/m) a driver turns who only corrects the course.
const CORRECTS: f64 = 0.015;

/// Does a car at `p`, driving towards `dir`, meet a vehicle on the road `kept` (`way_kept`)
/// with room for both, their middles more than `touching` apart (#5528)?
pub fn meets_beside(
    net: &Network,
    kept: &Option<WayKept>,
    p: DVec3,
    dir: DVec2,
    touching: f64,
) -> bool {
    let Some(WayKept { lanes, off, swerve }) = kept else {
        return false;
    };
    let near = lanes
        .iter()
        .filter_map(|&l| net.lanes[l].nearest_point(p).map(|(s, d)| (l, s, d)))
        .min_by(|a, b| a.2.total_cmp(&b.2));
    near.is_some_and(|(l, s, d)| {
        let (at, h) = net.lanes[l].at(s);
        let (sin, cos) = (h as f64).to_radians().sin_cos();
        let to_the_right = (p - at).truncate().dot(DVec2::new(cos, -sin));
        // (past the end of the way it is not known which way the vehicle goes on)
        let past = lanes.last() == Some(&l) && s >= net.lanes[l].length() - 0.1;
        d - off > touching
            && dir.dot(DVec2::new(sin, cos)) < -0.8
            && swerve * to_the_right <= 0.0
            && !past
    })
}

/// `in_player_box` with the stretch ahead of the bus bent along the arc it is turning on
/// (`turn`: its curvature, 1/m, positive to the right): a band `wide` to either side of
/// the arc its centre runs along, from `behind` back to `ahead` metres on (the body's own
/// box, without the widening, is the caller's). Straight ahead, as before, the reach of a bus driving through a bend at
/// speed lay across the oncoming lane, and the cars coming the other way braked hard for a
/// bus that was never going to be where they were.
#[allow(clippy::too_many_arguments)]
pub fn in_player_sweep(
    p: DVec3,
    centre: DVec3,
    fwd: DVec2,
    right: DVec2,
    wide: f64,
    body: f64,
    ahead: f64,
    behind: f64,
    turn: f64,
) -> bool {
    if turn.abs() < 1e-4 || ahead <= body {
        return in_player_box(p, centre, fwd, right, wide, ahead, behind);
    }
    if (p.z - centre.z).abs() >= 4.0 {
        return false;
    }
    // in the bus's frame (x right, y ahead) the arc runs round the turning centre (1/turn, 0)
    let rel = p.truncate() - centre.truncate();
    let (x, y) = (rel.dot(right), rel.dot(fwd));
    let radius = 1.0 / turn.abs();
    let (vx, vy) = (x - 1.0 / turn, y);
    let along = vy.atan2(-turn.signum() * vx) * radius;
    ((vx * vx + vy * vy).sqrt() - radius).abs() <= wide && along >= -behind && along <= ahead
}

/// The curvature (1/m, positive to the right) of the player's path from its last two boxes
/// `dt` apart, smoothed into `before`: none for a bus creeping or standing, whose heading
/// says little about where it goes.
pub fn player_turn_of(
    before: f64,
    last: Option<PlayerBox>,
    now: Option<PlayerBox>,
    dt: f32,
) -> f64 {
    let (Some(a), Some(b)) = (last, now) else {
        return 0.0;
    };
    let speed = b.4.abs() as f64;
    if speed < 1.0 || dt <= 0.0 || (b.0 - a.0).length() > 5.0 + speed * dt as f64 * 2.0 {
        return 0.0;
    }
    let turned = (b.1 - a.1 + 540.0).rem_euclid(360.0) - 180.0;
    let k = (turned.to_radians() / (speed * dt as f64) * (b.4 as f64).signum()).clamp(-0.2, 0.2);
    // (over about a third of a second: a frame's heading jitters)
    before + (k - before) * (dt as f64 / 0.3).min(1.0)
}

/// Whether the point `p` of a car's way lies in the player's box round `centre` (`wide` to
/// either side, `ahead` in front and `behind` behind it) - on the same level only: a bus
/// under a bridge held up the traffic on the bridge above it (#753). 4 m, as for the other
/// vehicles' bodies.
pub fn in_player_box(
    p: DVec3,
    centre: DVec3,
    fwd: DVec2,
    right: DVec2,
    wide: f64,
    ahead: f64,
    behind: f64,
) -> bool {
    let rel = p.truncate() - centre.truncate();
    let (x, y) = (rel.dot(right), rel.dot(fwd));
    x.abs() <= wide && y <= ahead && y >= -behind && (p.z - centre.z).abs() < 4.0
}

/// A timetable bus indicating out of its bay is let out by the cars coming up behind it for
/// this long (s) at most: one that indicates for longer is passed.
pub const LET_BUS_OUT_FOR: f32 = 20.0;
/// How far back a car begins to let it out (m).
pub const LET_BUS_OUT_LOOK: f32 = 60.0;

impl TrafficSim {
    /// An AI timetable bus standing in its bay, closing its doors with its indicator out
    /// towards the traffic: a car coming up behind it in its lane lets it out and keeps
    /// behind it until it has gone, as the player's bus is let out (`letting_out`) - where
    /// the map's country makes drivers let a bus leave its stop (`TrafficLaws::let_bus_out`;
    /// OMSI's traffic does not). Only a car that can still stop comfortably:
    /// one too close drives on, and the bus waits for the gap after it
    /// (`pull_out_blocked`). Without this, a bus in a bay on a busy road stood indicating
    /// until the traffic happened to leave it a gap. The car keeps behind it until it is back
    /// in the lane (`BusService::pulling_out`), not only until its doors are shut: the bus
    /// leaves the bay over as much as 30 m, and a car let go at once came up beside it. The
    /// comfortable stop is asked only when it begins (`AiCar::letting_bus`): braking for the
    /// bus does not keep the gap above it all the way, and a car that let go of it half way
    /// sped up again and came up beside it as it pulled out.
    /// `lead` with the bus put in, if nearer.
    pub(super) fn let_ai_bus_out(&mut self, i: usize, lead: LeadOf, by_lane: &ByLane) -> LeadOf {
        let mut kept = None;
        let best = if self.laws.let_bus_out {
            self.buses_let_out(i, lead, by_lane, &mut kept)
        } else {
            lead
        };
        self.cars[i].letting_bus = kept.map(|k: (f32, u64)| k.1);
        best
    }

    /// `let_ai_bus_out`'s look along car `i`'s lanes; `kept`: the nearest bus it lets out
    /// (gap, id).
    fn buses_let_out(
        &self,
        i: usize,
        lead: LeadOf,
        by_lane: &ByLane,
        kept: &mut Option<(f32, u64)>,
    ) -> LeadOf {
        let st = &self.cars[i].state;
        let comfortable = st.speed * st.speed / (2.0 * st.decel.max(1.0));
        let mut best = lead;
        // along its planned lanes, the lengths added up (from where it is: `way_lanes`, with
        // nothing collected): a bus pulling out just past the joint with the next lane piece
        // is seen while the car can still stop for it
        let (first, from, rest): (usize, f32, &mut dyn Iterator<Item = usize>) = match st.change {
            Some(c) => (c.to, c.s_to, &mut st.change_plan.iter().copied()),
            None => (st.lane, st.s, &mut st.upcoming()),
        };
        let (mut lane, mut off) = (first, -from);
        loop {
            self.let_bus_out_on(i, (lane, off), comfortable, by_lane, &mut best, kept);
            off += self.net.lanes[lane].length();
            if off - st.front >= LET_BUS_OUT_LOOK {
                break;
            }
            match rest.next() {
                Some(l) => lane = l,
                None => break,
            }
        }
        best
    }

    /// `let_ai_bus_out` on `lane`, which begins `off` m from car `i`'s origin.
    fn let_bus_out_on(
        &self,
        i: usize,
        (lane, off): (usize, f32),
        comfortable: f32,
        by_lane: &ByLane,
        best: &mut LeadOf,
        kept: &mut Option<(f32, u64)>,
    ) {
        let st = &self.cars[i].state;
        let letting = self.cars[i].letting_bus;
        for &(j, s, _, foreign) in by_lane.get(&lane).map(Vec::as_slice).unwrap_or(&[]) {
            let o = &self.cars[j];
            let leaving = o.bus.as_ref().is_some_and(|b| {
                b.phase_t < LET_BUS_OUT_FOR
                    && match b.phase {
                        Phase::Closing => o.state.signal != 0,
                        Phase::Running => b.pulling_out,
                        _ => false,
                    }
            });
            // (back in the lane: an ordinary lead from here on)
            if j == i || foreign || !leaving || o.state.lateral.abs() <= bus_service::ALIGNED {
                continue;
            }
            let gap = off + s - o.state.rear - st.front;
            // (the comfortable stop asked of a bus it does not let out yet only)
            if !(0.5..LET_BUS_OUT_LOOK).contains(&gap)
                || (gap < comfortable && letting != Some(o.id))
            {
                continue;
            }
            if kept.is_none_or(|k| gap < k.0) {
                *kept = Some((gap, o.id));
            }
            if best.is_none_or(|x| gap < x.0.gap) {
                let l = Lead {
                    gap,
                    speed: o.state.speed.max(0.0),
                    acc: 0.0,
                };
                *best = Some((l, Some(j)));
            }
        }
    }
}

/// A driver released from a nearby lane conflict creeps at most this fast
/// (5 km/h). A vehicle physically in the way still takes precedence.
pub const IGNORE_CREEP: f32 = 5.0 / 3.6;
pub const IGNORE_CLOSE: f32 = 12.0;

impl AiCar {
    /// The most acceleration it may use now: `PULL_OUT_ACCEL` edging out round something
    /// standing close ahead; up to `IGNORE_CREEP` and no faster, eased in over half a second,
    /// while it edges past the other vehicle.
    pub(super) fn creep_cap(&self) -> Option<f32> {
        let edging = self
            .passing
            .filter(|p| p.creep && !p.aborted && self.state.odometer < p.block + CREEP_PAST)
            .map(|_| PULL_OUT_ACCEL);
        if !self.ignoring {
            return edging;
        }
        // (down to the creep within its ordinary braking: it may have sped up while the other
        // was still further than `IGNORE_CLOSE` ahead, and the cap has no floor where it is
        // applied - `decel`, its comfortable braking, would not slow it in those 12 m)
        let to_creep = ((IGNORE_CREEP - self.state.speed) / 0.5)
            .clamp(-self.state.ordinary_brake, PULL_OUT_ACCEL);
        Some(edging.map_or(to_creep, |c| c.min(to_creep)))
    }
}
