//! Room on the floor for what people push and pull: who stands somewhere leaves it free.

use super::*;

/// A standing person's own room on the floor (m).
const BODY: f32 = 0.2;

/// Whether what `carry` takes on the floor at `at`, facing `yaw` (radians), reaches
/// somebody standing at `q`.
fn reaches(carry: Carry, at: DVec2, yaw: f64, q: DVec2) -> bool {
    let Some((front, back, half)) = carry.floor_reach() else {
        return false;
    };
    let (f, d) = (DVec2::new(yaw.sin(), yaw.cos()), q - at);
    let along = d.dot(f);
    along < (front + BODY) as f64
        && along > -(back + BODY) as f64
        && d.perp_dot(f).abs() < (half + BODY) as f64
}

impl PeopleSim {
    /// The places of `bus` that `off` rules out, and the standing places where `carry` would
    /// reach into somebody, or somebody's piece into them.
    pub(super) fn roomy(&self, carry: Carry, bus: BusId, cabin: &Cabin, off: &[bool]) -> Vec<bool> {
        let at = |s: &Seat| s.pos.truncate().as_dvec2();
        let taken = |k: usize| {
            let seats = self.seats.get(&bus);
            seats.is_some_and(|t| t.get(k).copied().unwrap_or(false))
        };
        let pieces: Vec<(usize, Carry, f64)> = (self.people.iter())
            .filter(|h| h.carry.floor_reach().is_some())
            .filter_map(|h| match &h.state {
                State::Pax(x) if x.bus == Some(bus) || x.inside == Some(bus) => {
                    let seat = cabin.seats.get(x.seat?).filter(|s| !s.seated)?;
                    let yaw = belongings::riding_yaw(h.carry, seat, cabin);
                    Some((x.seat?, h.carry, yaw))
                }
                _ => None,
            })
            .collect();
        let tight = |k: usize, s: &Seat| {
            let yaw = belongings::riding_yaw(carry, s, cabin);
            pieces
                .iter()
                .any(|&(m, c, yaw)| m != k && reaches(c, at(&cabin.seats[m]), yaw, at(s)))
                || (cabin.seats.iter().enumerate())
                    .any(|(m, o)| m != k && taken(m) && reaches(carry, at(s), yaw, at(o)))
        };
        (cabin.seats.iter().enumerate())
            .map(|(k, s)| {
                off.get(k).copied().unwrap_or(false)
                    || (!s.seated && !s.wheelchair && !taken(k) && tight(k, s))
            })
            .collect()
    }

    /// The way (radians) `i` faces at waiting place `sp`: the place's own, turned where what
    /// they push would reach into a neighbour.
    pub(super) fn waiting_yaw(&self, i: usize, sp: &WaitSpot) -> f64 {
        let face = sp.face.to_radians();
        let carry = self.people[i].carry;
        if (sp.height != 0.0 && !carry.stands()) || carry.floor_reach().is_none() {
            return face;
        }
        let at = sp.pos.truncate();
        let near: Vec<DVec2> = (self.people.iter().enumerate())
            .filter(|&(j, _)| j != i)
            .filter_map(|(_, h)| match &h.state {
                State::Pax(x) if x.inside.is_none() => {
                    let s = self.stops.get(&x.stop?)?;
                    Some(s.spots.get(x.spot?)?.pos.truncate())
                }
                _ => None,
            })
            .collect();
        [0.0f64, 45.0, -45.0, 90.0, -90.0, 135.0, -135.0, 180.0]
            .into_iter()
            .map(|turn| wrap(face + turn.to_radians()))
            .find(|&yaw| !near.iter().any(|&q| reaches(carry, at, yaw, q)))
            .unwrap_or(face)
    }

    /// Whether waiting place `sp` has no room for `carry`: somebody else than `me` waits in
    /// reach of it, or with a piece that reaches there.
    pub(super) fn tight_spot(&self, me: Option<usize>, carry: Carry, sp: &WaitSpot) -> bool {
        let at = sp.pos.truncate();
        self.people.iter().enumerate().any(|(j, h)| {
            let State::Pax(x) = &h.state else {
                return false;
            };
            let Some(o) = (x.stop.and_then(|s| self.stops.get(&s)))
                .zip(x.spot)
                .and_then(|(s, k)| s.spots.get(k))
            else {
                return false;
            };
            let q = o.pos.truncate();
            Some(j) != me
                && x.inside.is_none()
                && (reaches(carry, at, sp.face.to_radians(), q)
                    || reaches(h.carry, q, x.target_yaw, at))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::pax_stops::brt_tests::setup;
    use super::*;

    #[test]
    fn a_place_in_a_pram_is_the_last_one_taken() {
        let (mut h, mut bus) = setup("floor-room", None);
        let cabin = Arc::get_mut(&mut bus.cabin).unwrap();
        let place = |y: f32| Seat {
            seated: false,
            wheelchair: false,
            rot: 0.0,
            pos: Vec3::new(0.0, y, 0.4),
            ..cabin.seats[0].clone()
        };
        cabin.seats = vec![place(0.0), place(0.8), place(3.0)];
        let cabin = bus.cabin.clone();
        h.people.truncate(1);
        h.people[0].carry = Carry::Pram;
        if let State::Pax(x) = &mut h.people[0].state {
            (x.bus, x.inside, x.seat) = (Some(bus.id), Some(bus.id), Some(0));
        }
        h.seats.insert(bus.id, vec![true, false, false]);
        assert_eq!(
            h.roomy(Carry::None, bus.id, &cabin, &[]),
            [false, true, false]
        );
        h.people[0].carry = Carry::None;
        assert_eq!(h.roomy(Carry::None, bus.id, &cabin, &[]), [false; 3]);
        // (a wheelchair behind them would roll into their back)
        h.seats.insert(bus.id, vec![false, true, false]);
        assert_eq!(
            h.roomy(Carry::Pram, bus.id, &cabin, &[]),
            [true, false, false]
        );
    }

    #[test]
    fn a_pram_at_the_stop_has_nobody_in_it() {
        let (mut h, _) = setup("floor-spot", None);
        let spot = |y: f64| WaitSpot {
            pos: DVec3::new(0.0, y, 0.0),
            face: 0.0,
            height: 0.0,
        };
        let s = h.stops.get_mut(&42).unwrap();
        s.spots = vec![spot(0.0), spot(0.7), spot(1.4), spot(9.0)];
        s.taken = vec![false, true, false, false];
        h.people.truncate(1);
        if let State::Pax(x) = &mut h.people[0].state {
            (x.stop, x.spot, x.inside) = (Some(42), Some(1), None);
        }
        for _ in 0..20 {
            let k = h.take_spot(42, Carry::Pram).unwrap();
            assert!(k >= 2, "{k}: the pram in their back");
            h.free_spot(42, k);
        }
        h.people[0].carry = Carry::Pram;
        for _ in 0..20 {
            let k = h.take_spot(42, Carry::None).unwrap();
            assert!(k != 2, "in their pram");
            h.free_spot(42, k);
        }
    }

    #[test]
    fn a_pram_with_no_other_place_is_turned_away_from_the_neighbour() {
        let (mut h, _) = setup("floor-turn", None);
        let spot = |y: f64| WaitSpot {
            pos: DVec3::new(0.0, y, 0.0),
            face: 0.0,
            height: 0.0,
        };
        let s = h.stops.get_mut(&42).unwrap();
        (s.spots, s.taken) = (vec![spot(0.0), spot(0.9)], vec![true; 2]);
        let ty = h.people[0].ty.clone();
        h.people = (0..2)
            .map(|k| {
                let mut p =
                    super::super::ticket_hook_tests::boarding(&ty, k + 1, Task::WaitingForBus);
                if let State::Pax(x) = &mut p.state {
                    (x.stop, x.spot, x.inside) = (Some(42), Some(k as usize), None);
                }
                p
            })
            .collect();
        let sp = h.stops[&42].spots[0].clone();
        assert_eq!(h.waiting_yaw(0, &sp), 0.0);
        h.people[0].carry = Carry::Pram;
        assert!(h.waiting_yaw(0, &sp).abs() > 0.7);
    }

    #[test]
    fn a_pram_is_pushed_behind_the_one_ahead_not_into_them() {
        let (mut h, bus) = setup("floor-push", None);
        let ty = h.people[0].ty.clone();
        h.people.clear();
        for (id, y) in [(1, 0.0), (2, 1.0)] {
            let mut p = super::super::ticket_hook_tests::boarding(&ty, id, Task::InBusToPlace);
            let at = DVec3::new(0.0, y, 0.4);
            (p.position, p.place) = (at, Place::Bus(bus.id, at.as_vec3()));
            p.heading = 0.0;
            if let State::Pax(x) = &mut p.state {
                (x.pos, x.yaw, x.st) = (at, 0.0, 5);
                (x.bus, x.inside) = (Some(bus.id), Some(bus.id));
            }
            h.people.push(p);
        }
        let ix: HashMap<BusId, usize> = [(bus.id, 0)].into_iter().collect();
        let buses = [bus];
        let block = |h: &PeopleSim, i| h.pax_blockers(i, &buses, &ix).0;
        assert_eq!((block(&h, 0), block(&h, 1)), (0, 0));
        h.people[0].carry = Carry::Pram;
        assert!(block(&h, 0) >= 2, "into their back");
        assert_eq!(block(&h, 1), 0, "the one ahead walks on");
    }
}
