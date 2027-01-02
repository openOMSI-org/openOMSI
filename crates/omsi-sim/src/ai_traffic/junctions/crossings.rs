//! Who holds a car where the lanes of a junction cross its way: everybody on or coming to
//! those lanes, the vehicles the AI does not drive, and the people on the crossings.

use super::joining::{FOLLOWING, JOIN_SPEED, JOINING, Spare};
use super::*;
use crate::traffic::Crossing;

/// How far ahead to weigh a conflict before entering a junction, in metres.
const ENTRY_LOOKAHEAD: f32 = 25.0;

/// The car that looks at a junction on its way, the same for each of the junction's
/// crossings.
struct Approach<'a> {
    net: &'a Network,
    /// (see `beside`)
    beside: std::cell::OnceCell<(bool, f32)>,
    i: usize,
    car: &'a AiCar,
    jn: &'a Junction,
    reservations: &'a HashMap<usize, Vec<usize>>,
    /// (Omsi.exe: a vehicle whose script sets `TrafficPriority` takes a junction ahead of
    /// any reservation but one of a vehicle already on the path, FUN_00716970; here an
    /// emergency vehicle on an active drive, `emergency`)
    prio: bool,
    /// On the movement kept for it, it waits only for who is in the junction or has decided
    /// to go: not for those that stand for it.
    reserved: bool,
    committed: bool,
    patience: f32,
    long_waiter: bool,
    /// How long it has stood first at its line (s).
    waited: f32,
    explain: bool,
}

/// A place where lane `l` of the car's way meets lane `m`.
struct Meeting<'a> {
    l: usize,
    m: usize,
    c: &'a Crossing,
    /// From the car's origin to where the two centre lines cross, and to where the bodies
    /// begin to meet.
    point: f32,
    meet: f32,
    /// This car's front to the meeting place.
    my_room: f32,
    must_yield: bool,
    equals: bool,
    signed: bool,
    waiting_inside: bool,
    /// Inside, it brakes for this meeting place already and can still stop there.
    still_waiting: bool,
    decided: bool,
    sign_hold: bool,
}

/// Another car on or coming to the lane of a [`Meeting`], still short of being through.
struct Rival<'a> {
    j: usize,
    car: &'a AiCar,
    is_on: bool,
    /// Its front to the meeting place.
    theirs: f32,
    /// When it arrives there, when this car does, and when this car is through (s).
    t_j: f32,
    t_mine: f32,
    t_clear: f32,
    claimed: bool,
    queued: bool,
    waits_short: bool,
    /// A bus standing at its stop with its doors open, or waiting for its time.
    at_stop: bool,
}

/// Does a car come beside the road it joins at `c`? Where lanes only weave it does not.
fn joint(c: &Crossing) -> bool {
    c.joins && !c.merge && !c.weaves
}

/// Is `car`, `room` m before `c`, braking to stop before it comes beside the road there? It
/// has not changed its mind, however late it brakes.
fn brakes_for(car: &AiCar, c: &Crossing, room: f32) -> bool {
    let v = car.state.speed;
    joint(c) && car.yielding && room > v * v / MAX_BRAKE - 0.5
}

impl Approach<'_> {
    /// At a joint of several pieces the car comes beside the road, in the way of its traffic:
    /// is it too late to stop before one of them, and the first where it still can.
    fn beside(&self) -> (bool, f32) {
        *self.beside.get_or_init(|| {
            let st = &self.car.state;
            let least = st.front + st.speed * st.speed / MAX_BRAKE - 0.5;
            let pieces = self.jn.lanes.iter().flat_map(|&(l, dl)| {
                let joints = self.net.crossings[l].iter().filter(|c| joint(c));
                joints.map(move |c| dl + c.at - c.before)
            });
            pieces.fold((false, f32::MAX), |(late, first), p| {
                if p > least {
                    (late, first.min(p))
                } else {
                    (true, first)
                }
            })
        })
    }

    /// Where the car stops for who holds it at `mt`: before it comes beside the road, if it can.
    fn stop_place(&self, mt: &Meeting) -> f32 {
        if mt.c.joins && mt.must_yield {
            mt.meet.min(self.beside().1)
        } else {
            mt.meet
        }
    }

    /// The room a car wants to go in ahead of another. One that would come to a stop beside the
    /// road goes on with less: stopping there it is more in the way.
    fn spare(&self) -> Spare {
        if self.car.state.speed > JOIN_SPEED && self.beside().0 {
            FOLLOWING
        } else {
            JOINING
        }
    }
}

impl Weighing {
    fn stop_before(&mut self, place: f32) {
        self.stop_at = Some(self.stop_at.unwrap_or(f32::MAX).min(place));
    }

    /// Something holds the car at `mt`.
    fn hold(&mut self, ap: &Approach, mt: &Meeting, hard: bool) {
        self.sign_yield |= mt.sign_hold;
        let place = ap.stop_place(mt);
        self.nearest = Some(self.nearest.unwrap_or(f32::MAX).min(place));
        if ap.jn.inside && (hard || mt.waiting_inside) {
            self.stop_before(place);
        }
    }

    /// [`Self::hold`] by the car `who` (its id, and why).
    fn held_by(&mut self, ap: &Approach, mt: &Meeting, hard: bool, who: (u64, Hold)) {
        self.by = self.by.or(Some(who.0));
        self.holds.push(who);
        self.hold(ap, mt, hard);
    }
}

impl TrafficSim {
    /// The two crossing lanes' directions, priority and signs.
    fn crossing_rank(&self, l: usize, m: usize) -> (bool, bool, bool) {
        let oncoming = crate::traffic::wrap_deg(
            self.net.lanes[m].start_heading() - self.net.lanes[l].start_heading(),
        )
        .abs()
            > 135.0;
        let must_yield = self.net.must_yield(l, m);
        // between equals (no sign, no turn across the other) whoever gets there first
        // goes first (Omsi.exe: the path reserved first): the later one gives way
        // as to the right of way (see `FIRST_COME_MARGIN`)
        let equals = !must_yield && !self.net.must_yield(m, l);
        // signs decide between the two (a priority road, a ring) - and so does the
        // turn across the oncoming traffic, which gives way to it whoever decided
        // first (Omsi.exe FUN_00716970: a vehicle turning left yields to one that does
        // not, whatever was reserved). Decided by being first, a turn claimed from far
        // off held the oncoming queue at its green, half the cars of that approach
        // went through (#2431).
        let across = if self.net.left_hand { 2 } else { 1 };
        let signed = self.net.signed(l, m)
            || (oncoming
                && (self.net.lanes[l].turn == across) != (self.net.lanes[m].turn == across));
        (must_yield, equals, signed)
    }

    /// `junction_stop`'s look at everybody on or coming to the lanes that cross car `i`'s
    /// way through junction `jn`, and at the people on its crossings.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn weigh_crossings(
        &self,
        i: usize,
        jn: &Junction,
        way: &[(usize, f32)],
        on_lane: &HashMap<usize, Vec<(usize, f32, f32, bool)>>,
        coming: &HashMap<usize, Vec<(usize, f32)>>,
        reservations: &HashMap<usize, Vec<usize>>,
        walkers: &HashMap<usize, Vec<f32>>,
        committed: bool,
        patience: f32,
        long_waiter: bool,
        waited: f32,
        explain: bool,
        stop_at: Option<f32>,
    ) -> Weighing {
        let car = &self.cars[i];
        let prio = self.emergency.is_siren(car.id);
        let ap = Approach {
            net: &self.net,
            beside: Default::default(),
            i,
            car,
            jn,
            reservations,
            prio,
            reserved: prio && self.emergency.holds_movement(car.id, jn.lanes[0].0),
            committed,
            patience,
            long_waiter,
            waited,
            explain,
        };
        let mut out = Weighing {
            stop_at,
            ..Default::default()
        };
        for &(l, dl) in &jn.lanes {
            for c in &self.net.crossings[l] {
                if way.iter().any(|w| w.0 == c.other) {
                    continue; // its own way
                }
                let Some(mt) = self.meeting(&ap, l, dl, c) else {
                    continue;
                };
                // (from further off: only for whoever joins from a slip road, `seen_coming`)
                let far = |(j, d, _): (usize, f32, bool)| {
                    d > c.other_at + way_seen(self.cars[j].state.speed)
                };
                for toward in vehicles_toward(on_lane, coming, mt.m, c.other_at) {
                    if far(toward) && !(mt.c.joins && self.net.alongside(l, mt.m)) {
                        continue;
                    }
                    // Look beyond the usual 25 m here. At city speeds we need
                    // that room to slow down before reaching the entry.
                    if !out.make_gap && self.can_make_gap(&ap, &mt, toward.0) {
                        out.make_gap = true;
                    }
                    if let Some(rival) = self.rival(&ap, &mt, toward) {
                        self.weigh_rival(&ap, &mt, &rival, &mut out);
                    }
                }
                self.weigh_way_users(&ap, &mt, &mut out);
            }
            // people on a zebra or a signalled crossing
            if self.people_crossing(
                l,
                dl,
                car.state.front,
                walkers,
                explain.then_some(&mut out.why),
                &mut out.stop_at,
            ) {
                out.hard = true;
                out.people = true;
            }
        }
        out
    }

    /// Start slowing for the first driver waiting to cross or merge. Keep
    /// our claim until the usual low-speed courtesy rule lets that driver go.
    fn can_make_gap(&self, ap: &Approach, mt: &Meeting, j: usize) -> bool {
        let o = &self.cars[j];
        let st = &ap.car.state;
        if !courtesy::waits_long(o.state.yield_time, &self.net, mt.c, mt.m, mt.l)
            || !o.yielding
            || o.state.speed >= 0.3
            || o.light_hold
            || o.exit_wait
            || o.wait_at.is_none_or(|at| at - o.state.front >= 3.0)
            || ap.i == j
            || ap.car.light_hold
            || ap.jn.inside
            || mt.must_yield
            || ap.prio
            || ap.car.is_bus()
            || ap.car.is_rail()
            || !courtesy::offers_gap(st.yield_time, ap.car.yield_pass > self.time, false)
            // The regular courtesy check only sees conflicts within 25 m.
            // Keep slowing until both its speed and distance tests apply.
            || (st.speed < COURTESY_SPEED && mt.my_room <= ENTRY_LOOKAHEAD)
            || ap.jn.lanes[0].1 - st.front < st.speed * st.speed / (2.0 * st.decel) + 1.0
            || self.geo_prev.get(j).copied().flatten() == Some(ap.car.id)
            || o.lead_info.is_some_and(|(_, gap)| gap < 8.0)
        {
            return false;
        }
        // Check both approaches, including signals mounted on the lane before the junction.
        let unsignalled = |jn: &Junction| {
            jn.lanes.iter().all(|&(l, _)| {
                let lane = &self.net.lanes[l];
                !lane.ring
                    && lane.traffic_light.is_none()
                    && self.net.prev[l]
                        .iter()
                        .all(|&p| self.net.lanes[p].traffic_light.is_none())
            })
        };
        courtesy::weaves_at_light(&self.net, mt.c, mt.m, mt.l)
            || unsignalled(ap.jn)
                && self
                    .junction_ahead(&self.way_lanes(&o.state, 100.0))
                    .is_some_and(|jn| {
                        !jn.inside && jn.lanes.iter().any(|&(l, _)| l == mt.m) && unsignalled(&jn)
                    })
    }

    /// The meeting place `c` of junction lane `l`, which starts `dl` metres from the car's
    /// origin (None: the car has passed it).
    fn meeting<'a>(
        &self,
        ap: &Approach,
        l: usize,
        dl: f32,
        c: &'a Crossing,
    ) -> Option<Meeting<'a>> {
        let (st, m) = (&ap.car.state, c.other);
        let point = dl + c.at;
        // Where the bodies meet (`Crossing::before`/`after`): two paths that cross at a
        // shallow angle, or two turns bending towards each other, bring the cars
        // together metres before their centre lines cross (two turning cars used to
        // touch while the one that gave way still rolled towards "its" point). Paths
        // that run into one another (a merge) are ordered at the joint itself.
        if point + c.after < -ap.car.tail - 0.3 {
            return None; // passed already
        }
        let (must_yield, equals, signed) = self.crossing_rank(l, m);
        let meet = point - c.before;
        let my_room = meet - st.front;
        // A car already braking for this crossing can stop closer than the
        // reserve used to decide whether to start braking. Keep its yield
        // while it follows the turn, even as it enters the next arc.
        let still_waiting = ap.jn.inside
            && must_yield
            && ap.car.yielding
            && ap
                .car
                .wait_at
                .is_some_and(|at| (at - meet).abs() <= crate::traffic::STOP_LINE_GAP)
            // Keep a reserved yield during the ramp to emergency braking.
            && my_room > st.speed * st.speed / (2.0 * MAX_BRAKE);
        let stops =
            stops_before(st.speed, my_room) || still_waiting || brakes_for(ap.car, c, my_room);
        let me_yields_by_sign = signed && must_yield && !ap.prio && stops;
        // standing in the junction before a meeting place where it gives way (pulled
        // in to turn across the oncoming traffic, held up in a queue): it gives way
        // there as at a line
        let waiting_inside =
            ap.jn.inside && (st.speed < 0.5 || still_waiting) && my_room > 0.0 && must_yield;
        // (rolled over its line to stop before the meeting place, it is not decided)
        let decided = (ap.committed || ap.jn.inside) && !me_yields_by_sign && !waiting_inside;
        Some(Meeting {
            l,
            m,
            c,
            point,
            meet,
            my_room,
            must_yield,
            equals,
            signed,
            waiting_inside,
            still_waiting,
            decided,
            // (judged alike claimed or not: a car too fast for its line but able to stop
            // before the meeting place claimed and gave up its claim by turns)
            sign_hold: me_yields_by_sign,
        })
    }

    /// Car `j`, `dj` metres from where its lane crosses (`is_on`: on that lane already), as
    /// this car sees it at `mt`. None: it is none of this car's concern there.
    fn rival(
        &self,
        ap: &Approach,
        mt: &Meeting,
        (j, dj, is_on): (usize, f32, bool),
    ) -> Option<Rival<'_>> {
        if j == ap.i {
            return None;
        }
        let st = &ap.car.state;
        let (o, c) = (&self.cars[j], mt.c);
        // A turning car's nose can make through traffic brake before the
        // conflict line. Keep yielding until that driver can actually stop.
        if self.geo_prev.get(j).copied().flatten() == Some(ap.car.id) {
            let room = dj - c.other_before - o.state.front;
            if ap.car.yield_to != Some(o.id)
                || o.state.speed < STANDING
                || room > firm_stop(o.state.speed)
            {
                return None;
            }
        }
        if dj + c.other_after < -o.tail - 0.3 {
            return None; // it is through
        }
        let t_clear = time_to(mt.point + c.after + ap.car.tail + 0.3, st.speed, st.accel)
            + if st.speed < 0.5 { st.reaction } else { 0.0 };
        // when this car's front gets to the meeting place
        let t_mine = time_to(mt.my_room, st.speed, st.accel)
            + if st.speed < 0.1 { st.reaction } else { 0.0 };
        // A meeting place far into the junction's way (the far side of a
        // roundabout its path runs round to) is not weighed at the line: the car
        // goes in behind the traffic already on its way and gives way there if
        // it has to (inside the junction every meeting place counts). Weighed
        // at the line, an entry waited for a gap of nine seconds on a ring that
        // never had one, and the queue behind it stood for minutes.
        if !ap.jn.inside && mt.my_room > ENTRY_LOOKAHEAD && !self.net.is_narrow(mt.l) {
            return None;
        }
        // A stalled car neither claims an imminent arrival nor accelerates
        // freely in the arrival prediction, even without a reservation.
        // (queued: right behind a car that stands - not at its own line)
        let queued = o.lead_info.is_some_and(|(lid, gap)| {
            gap < 8.0 && self.car_by_id(lid).is_some_and(|x| x.state.speed < 1.0)
        });
        // (a bus at its stop is not coming until its doors are shut, however close, #5122)
        let at_stop = o.state.speed < 0.1
            && o.bus
                .as_ref()
                .is_some_and(|b| b.at_stop() && b.standing_for(self.day_time) > 1.0);
        let stalled = at_stop
            || (o.stopped > 4.0 && o.state.speed < 0.1)
            || o.crawl >= 8.0
            || (o.state.speed < 1.5 && queued);
        let theirs = dj - c.other_before - o.state.front;
        // A car a red light holds short of the meeting place is not coming, claim or
        // no claim. A car inside a crossing object (on the stretch before a light
        // further in, or between two of its lights) still weighs its junction and
        // claims its way through it while it waits at red; counted as coming, that
        // claim held the cross traffic at its green until the waiting car had
        // stood for a few seconds, and again after every metre it crept on.
        let held_short =
            o.light_hold && o.light_at.is_some_and(|at| at <= dj - c.other_before + 0.5);
        // A driver just released at the line is still counted as stopped
        // during the reaction delay. Discarding that claim lets the next
        // side-road car take the gap before the first driver can move.
        let moving_off = o.state.yield_time > 0.0
            && !o.yielding
            && !queued
            && !at_stop
            && !o.exit_wait
            && (o.state.start_timer > 0.0 || o.state.acc > 0.0);
        let claimed = ap
            .reservations
            .get(&mt.m)
            .map(|r| r.contains(&j))
            .unwrap_or(false)
            && (!stalled || o.courtesy || moving_off)
            && !held_short;
        if ap.reserved && !is_on && !claimed {
            return None;
        }
        // it waits for someone else before this meeting place (a car that gives
        // way further on still rolls through here on its way to its line)
        let waits_short = o.light_hold
            || (o.yielding
                && !claimed
                && o.wait_at
                    .map(|w| w - 0.6 <= dj - c.other_before)
                    .unwrap_or(false));
        // (it arrives in `t_j` seconds)
        let t_j = crossing_arrival(&o.state, theirs, claimed, waits_short, stalled);
        Some(Rival {
            j,
            car: o,
            is_on,
            theirs,
            t_j,
            t_mine,
            t_clear,
            claimed,
            queued,
            waits_short,
            at_stop,
        })
    }

    /// Does `rival` hold the car at `mt`? What it comes to is added to `out`.
    fn weigh_rival(&self, ap: &Approach, mt: &Meeting, rival: &Rival, out: &mut Weighing) {
        let &Rival {
            j,
            car: o,
            is_on,
            theirs,
            t_j,
            t_mine,
            t_clear,
            claimed,
            queued,
            waits_short,
            at_stop,
        } = rival;
        let (st, me_id, l, m) = (&ap.car.state, ap.car.id, mt.l, mt.m);
        // Where the two run into one lane, one that goes in well ahead is followed, and
        // needs no more than that of the other either (see `joining`).
        let (mine, other) = ((ap.i, l, mt.my_room), (j, m, theirs));
        if mt.c.joins && (claimed || is_on) && !waits_short && self.follows_in(mine, other) {
            return;
        }
        if is_on && theirs <= 0.3 {
            // in the meeting place right now: unless this car is further in
            // already (then it is the other one that has to wait)
            let mine_in = -mt.my_room;
            let theirs_in = -theirs;
            let ahead = mine_in > 0.0
                && (mine_in > theirs_in + 0.3
                    || ((mine_in - theirs_in).abs() <= 0.3 && me_id > o.id));
            if !ahead {
                out.hard = true;
                out.held_by(ap, mt, true, (o.id, Hold::Body));
                if ap.explain {
                    out.why
                        .push(format!("car {} in the crossing of lanes {l}/{m}", o.id));
                }
            }
            return;
        }
        // (let in, or in there already with the other one standing behind it: it goes on)
        let stands_behind = !mt.c.merge && mt.my_room < 0.0 && o.state.speed <= JOIN_SPEED;
        if mt.c.joins && (o.letting_join == Some(me_id) || stands_behind) {
            return;
        }
        let o_prio = self.emergency.is_siren(o.id);
        if mt.c.joins && !o_prio && self.joins_ahead(mine, other, ap.spare()) {
            return;
        }
        // (see `too_close_to_pull_out`)
        if ap.jn.inside
            && !ap.committed
            && !ap.car.reserved.contains(&l)
            && !mt.waiting_inside
            && (mt.must_yield || mt.equals)
            && !ap.prio
            && !waits_short
            && too_close_to_pull_out(
                st.speed, mt.my_room, &o.state, o.yielding, theirs, t_j, t_clear,
            )
        {
            out.hard = true;
            out.held_by(ap, mt, true, (o.id, Hold::Rule));
            if ap.explain {
                out.why.push(format!("car {} with the right of way arrives at {l}/{m} in {t_j:.1} s, too close to stop for this one", o.id));
            }
            return;
        }
        // A driver going into a slow queue that lets him in, and the driver of
        // that queue letting him: both judge it by `lets_in` of the queue's car.
        // (between equals as well: the one who waits gave way by coming later)
        let ring_entry = self.net.lanes[l].ring != self.net.lanes[m].ring;
        let long_waiter = ap.long_waiter || courtesy::waits_long(ap.waited, &self.net, mt.c, l, m);
        let other_lets_in = long_waiter_may_be_let_in(long_waiter, ring_entry, ap.jn.inside)
            && (mt.must_yield || mt.equals)
            && !o_prio
            && courtesy::offers_gap(
                o.state.yield_time,
                o.yield_pass > self.time,
                ap.car.courtesy && ap.committed,
            )
            && lets_in(o.state.speed, o.state.decel, theirs);
        if other_lets_in {
            out.let_in = true;
            return;
        }
        let waiter = (o.courtesy && claimed)
            || (o.yielding
                && !queued
                && courtesy::waits_long(o.state.yield_time, &self.net, mt.c, m, l)
                && o.wait_at.is_some_and(|w| w - o.state.front < 3.0));
        if waiter
            && courtesy::offers_gap(
                st.yield_time,
                ap.car.yield_pass > self.time,
                o.courtesy && claimed,
            )
            && !ring_entry
            && !mt.must_yield
            && (self.net.must_yield(m, l) || mt.equals)
            && !ap.prio
            && lets_in(st.speed, st.decel, mt.my_room)
        {
            out.courtesy = true;
            out.held_by(ap, mt, false, (o.id, Hold::Courtesy));
            if ap.jn.inside {
                out.stop_before(mt.meet);
            }
            if ap.explain {
                out.why.push(format!(
                    "lets car {} in from its line at {l}/{m} (it has waited {:.0} s)",
                    o.id, o.state.yield_time
                ));
            }
            return;
        }
        // An early claim of a driver who gives way to this one by a sign does not
        // take the right of way while he can still stop (he judges it alike).
        // (with a margin: judged from its last step, a car right at the limit has
        // gone on by now, and both went)
        let they_yield_by_sign = mt.signed
            && !mt.must_yield
            && self.net.must_yield(m, l)
            && !o_prio
            && (brakes_for(o, mt.c, theirs)
                || theirs > firm_stop(o.state.speed) + 0.5 * o.state.speed + 2.0
                || (o.state.speed < STANDING && stops_before(o.state.speed, theirs)));
        if claimed || (is_on && o.state.speed > 0.5 && !waits_short) {
            if they_yield_by_sign {
                return;
            }
            // Both have decided (or this one is in the junction already): the one
            // that gets there first goes first, a tie goes to the lower number.
            // Otherwise two cars standing at their lines, each with a claim,
            // waited for each other for good.
            let first = !mt.decided
                || goes_first(
                    (t_j, theirs, o.state.speed, o.id),
                    (t_mine, mt.my_room, st.speed, me_id),
                );
            if first && t_j < t_clear * if mt.decided { 1.0 } else { ap.patience } + 1.0 {
                out.hard = true;
                let kind = if claimed && (!is_on || o.state.speed < 0.3) {
                    Hold::Claim
                } else {
                    Hold::Body
                };
                out.held_by(ap, mt, true, (o.id, kind));
                if ap.explain {
                    out.why.push(format!("car {} ({}) arrives at {l}/{m} in {t_j:.1} s, this one in {t_mine:.1} s, clear in {t_clear:.1} s [its v {:.2} stood {:.1} crawl {:.1} yielding {} lead {:?} lane {} theirs {:.1}]", o.id, if claimed { "claimed" } else { "on it" }, o.state.speed, o.stopped, o.crawl, o.yielding, o.lead_info, o.state.lane, theirs));
                }
            }
            return;
        }
        // a vehicle with priority goes before one without, whatever the lanes say;
        // one without gives way to it
        let later = mt.equals && t_j + FIRST_COME_MARGIN < t_mine;
        if (mt.decided && !mt.waiting_inside)
            || (ap.prio && !o_prio)
            || (!mt.must_yield && !later && !(o_prio && !ap.prio))
        {
            return;
        }
        // An entry to a ring gives way to the ring's traffic standing close before
        // the meeting place as well: it does not squeeze in ahead of a ring that
        // queues (one standing farther back is a stalled queue it may go past),
        // and its long wait does not outrank a ring car briefly stopped.
        let ring_queue = !at_stop
            && ring_queue_blocks(
                self.net.lanes[m].ring,
                self.net.lanes[l].ring,
                o.state.speed,
                theirs,
                ap.jn.inside,
                ap.long_waiter,
            );
        // the gap a driver takes in the main road's traffic: the critical gap of
        // 5 to 7.5 s (by driver), and time enough to be through
        // (where the two run into one lane the other only has to be able to
        // follow this car in: it need not be clear of the joint first, it must be
        // there well ahead of the other - the gap a driver takes to turn into a
        // road's traffic, not the one to cross it)
        let gap = if mt.c.joins {
            st.accept_gap.max(t_mine + 3.0) * ap.patience
        } else if mt.must_yield && o.state.speed > 3.0 {
            // An impatient driver still needs time to clear moving cross traffic.
            ((st.accept_gap + 2.0) * ap.patience).max(t_clear + 1.0)
        } else {
            (st.accept_gap + 2.0).max(t_clear + 1.0) * ap.patience
        };
        if ring_queue || t_j < gap {
            if !ring_queue && (t_j == f32::MAX || o.state.speed < 0.3) {
                out.soft.push(j);
                out.hold(ap, mt, false);
            } else {
                out.ruled = true;
                out.held_by(ap, mt, false, (o.id, Hold::Rule));
                if ap.explain {
                    out.why.push(format!("car {} has the right of way at {l}/{m}, arrives in {t_j:.1} s, clear in {t_clear:.1} s{}", o.id, if ring_queue { " (the ring's queue)" } else { "" }));
                }
            }
        }
    }

    /// The player's bus (and a LAN player's) on the lane of `mt` or coming to it, by the
    /// same rules: before, the cars saw it only as a box in their way a second and a half
    /// ahead, and pulled out of a side road in front of a bus coming along the main road, or
    /// turned across it.
    fn weigh_way_users(&self, ap: &Approach, mt: &Meeting, out: &mut Weighing) {
        let (st, l, m) = (&ap.car.state, mt.l, mt.m);
        for u in &self.way_users {
            let Some(&(_, dm)) = u.lanes.iter().find(|x| x.0 == mt.m) else {
                continue;
            };
            let (verdict, t_j, t_clear) = way_user_verdict(
                st,
                u,
                dm,
                mt.c,
                mt.point,
                ap.jn.inside && !mt.waiting_inside,
                mt.decided,
                ap.prio,
                (mt.must_yield, mt.equals),
                ap.patience,
            );
            // (where the two run into one lane: ahead of it with the room an AI car gets)
            let theirs = dm + mt.c.other_at - mt.c.other_before - u.half_len;
            let ahead =
                || self.joins_ahead_of((ap.i, l, mt.my_room), (m, theirs, u.speed), ap.spare());
            // (once inside too, by the same measure: it went in for that room, then braked in
            // the junction for the same bus)
            let on_its_way = verdict == Verdict::Hard && dm > 0.0 && ap.jn.inside;
            if (verdict == Verdict::Ruled || on_its_way) && mt.c.joins && !u.prio && ahead() {
                continue;
            }
            // (one on a long slip road went in before it looked at who comes along the road)
            let runs_in = verdict == Verdict::Free
                && ap.jn.inside
                && !ap.prio
                && mt.c.joins
                && t_j < f32::MAX
                && self.runs_in_front((ap.i, l, mt.my_room), m, (u.speed, t_j, t_clear))
                && !ahead();
            // (it is braking for this one already, and can stop)
            let waits_on = verdict == Verdict::Free
                && mt.still_waiting
                && mt.must_yield
                && !ap.prio
                && t_j < t_clear + 1.0;
            let verdict = if runs_in || waits_on {
                Verdict::Hard
            } else {
                verdict
            };
            // (in the way, or only having the right of way)
            let by_rule = match verdict {
                Verdict::Free => continue,
                Verdict::Hard => false,
                Verdict::Ruled => true,
            };
            out.ruled |= by_rule;
            out.hard |= !by_rule;
            out.by = out.by.or(Some(super::stats::WAITS_ON_PLAYER));
            if (by_rule && mt.waiting_inside) || (!by_rule && ap.jn.inside) {
                out.stop_before(mt.meet);
            }
            if ap.explain {
                out.why.push(if by_rule {
                    format!("the player's vehicle has the right of way at {l}/{m}, arrives in {t_j:.1} s, clear in {t_clear:.1} s")
                } else {
                    format!("the player's vehicle in or at the crossing of lanes {l}/{m} (arrives in {t_j:.1} s, this one is clear in {t_clear:.1} s)")
                });
            }
        }
    }
}
