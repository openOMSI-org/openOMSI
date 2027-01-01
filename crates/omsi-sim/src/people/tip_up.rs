//! The tip-up seats of a wheelchair area (`klappsitz*`) give way to a
//! wheelchair user: the area is theirs first. While one holds the bay by a
//! tip-up seat - reserved on the way to the bus, or settled in it - nobody
//! else takes that seat, and whoever sits on it gets up and goes elsewhere
//! (the seat's own script folds it once they are up, `fire_access_trigger`
//! folds it where it stands down empty). It is free again with the bay.
//! The seats come from the mod's scripts (`access_signals::tip_up_numbers`).

use super::*;

impl PeopleSim {
    /// Once a frame, before the passengers' ticks.
    pub(super) fn keep_tip_up_seats_folded(
        &mut self,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
    ) {
        self.tip_up_held.retain(|b, _| bus_ix.contains_key(b));
        for bn in buses {
            let tips = &bn.cabin.access_signals.tip_up_seats;
            let had = self.tip_up_held.remove(&bn.id).unwrap_or_default();
            if tips.is_empty() && had.is_empty() {
                continue;
            }
            let held = self.bays_held_by_wheelchairs(bn);
            let mut want = Vec::new();
            for &(seat, bay) in tips {
                if held.contains(&bay) && (had.contains(&seat) || self.clear_tip_up(bn, seat)) {
                    want.push(seat);
                }
            }
            for &k in had.iter().filter(|k| !want.contains(k)) {
                self.free_seat(bn.id, k);
            }
            if !want.is_empty() {
                self.tip_up_held.insert(bn.id, want);
            }
        }
    }

    /// The bays of `bn`'s tip-up seats a wheelchair user holds now.
    fn bays_held_by_wheelchairs(&self, bn: &BusNow) -> Vec<usize> {
        let taken = self.seats.get(&bn.id);
        let mut bays: Vec<usize> = bn
            .cabin
            .access_signals
            .tip_up_seats
            .iter()
            .map(|&(_, bay)| bay)
            .filter(|&bay| taken.is_some_and(|t| t.get(bay).copied().unwrap_or(false)))
            .collect();
        if bays.is_empty() {
            return bays;
        }
        bays.retain(|&bay| {
            (0..self.people.len()).any(|j| {
                self.people[j].carry == Carry::Wheelchair
                    && self
                        .pax(j)
                        .is_some_and(|p| p.seat == Some(bay) && p.bus.or(p.inside) == Some(bn.id))
            })
        });
        bays
    }

    /// Take tip-up seat `seat` of `bn` out of use: free, it is marked taken; held
    /// by a passenger sitting there or on the way to it, they move to another
    /// place first. False where it cannot be yet (nowhere else for them to go, or
    /// they are getting off and give it up anyway): tried again the next frame.
    fn clear_tip_up(&mut self, bn: &BusNow, seat: usize) -> bool {
        let n = bn.cabin.seats.len();
        let taken = self.seats.entry(bn.id).or_insert_with(|| vec![false; n]);
        if taken.len() < n {
            taken.resize(n, false);
        }
        if !taken[seat] {
            taken[seat] = true;
            return true;
        }
        let Some(j) = (0..self.people.len()).find(|&j| {
            self.pax(j)
                .is_some_and(|p| p.seat == Some(seat) && p.bus.or(p.inside) == Some(bn.id))
        }) else {
            // somebody else's (a player's avatar on it): theirs until they get up
            return false;
        };
        let p = self.pax(j).unwrap();
        let settling = matches!(p.task, Task::SittingInBus | Task::InBusToPlace);
        if p.inside == Some(bn.id) && !settling {
            return false;
        }
        let priority = self.wants_priority_seat(j);
        let masked = (self.people[j].carry == Carry::Pram)
            .then(|| belongings::off_for_pram(&bn.cabin.seats, &bn.places_off));
        let off = masked.as_deref().unwrap_or(&bn.places_off);
        let Some(away) = self.reserve_place_as(bn.id, &bn.cabin.seats, off, priority) else {
            return false;
        };
        self.move_to_place(j, away, bn);
        // (the seat stays marked: now for the bay, no longer for them)
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::people::pax_stops::brt_tests::setup;

    /// The setup bus with a seat, a second seat and a bay (places 0, 1, 2); the
    /// first seat is a tip-up seat of the bay. Passenger 0 is a wheelchair user
    /// with the bay reserved; passenger 1 sits on the tip-up seat.
    fn tip_up_bus(name: &str) -> (PeopleSim, BusNow) {
        let (mut h, mut bus) = setup(name, None);
        let cabin = Arc::get_mut(&mut bus.cabin).unwrap();
        cabin.accessible = true;
        let mut other = cabin.seats[0].clone();
        other.pos.y -= 1.0;
        other.floor.y -= 1.0;
        cabin.seats.push(other);
        let mut bay = cabin.seats[0].clone();
        bay.seated = false;
        bay.height = 0.0;
        bay.wheelchair = true;
        cabin.seats.push(bay);
        cabin.access_signals.tip_up_seats = vec![(0, 2)];
        let (second, _) = setup(&format!("{name}-2"), None);
        h.people.extend(second.people);
        h.people[1].id = 2;
        h.people[0].carry = Carry::Wheelchair;
        h.pax_mut(0).unwrap().seat = Some(2);
        let p = h.pax_mut(1).unwrap();
        p.inside = Some(bus.id);
        p.seat = Some(0);
        p.task = Task::SittingInBus;
        h.seats.insert(bus.id, vec![true, false, true]);
        (h, bus)
    }

    fn frame(h: &mut PeopleSim, bus: &BusNow) {
        let ix: HashMap<BusId, usize> = [(bus.id, 0)].into_iter().collect();
        h.keep_tip_up_seats_folded(std::slice::from_ref(bus), &ix);
    }

    #[test]
    fn whoever_sits_on_the_tip_up_seat_moves_for_the_wheelchair() {
        let (mut h, bus) = tip_up_bus("tip-up-move");
        frame(&mut h, &bus);
        let p = h.pax(1).unwrap();
        assert_eq!(p.seat, Some(1), "up and to the other seat");
        assert_eq!(p.task, Task::InBusToPlace, "walking there");
        assert_eq!(
            h.seats[&bus.id],
            [true, true, true],
            "the tip-up seat stays out of use"
        );
        // nobody new sits on it while the wheelchair user holds the bay
        h.free_seat(bus.id, 1);
        let places = bus.cabin.seats.clone();
        assert_eq!(h.reserve_place_as(bus.id, &places, &[], true), Some(1));
        assert_eq!(h.reserve_place_as(bus.id, &places, &[], true), None);
        // the bay given up: the seat is free again
        h.free_seat(bus.id, 2);
        h.pax_mut(0).unwrap().seat = None;
        frame(&mut h, &bus);
        assert_eq!(h.seats[&bus.id], [false, true, false]);
        assert!(h.tip_up_held.is_empty());
    }

    #[test]
    fn a_pram_in_the_bay_leaves_the_tip_up_seat_alone() {
        let (mut h, bus) = tip_up_bus("tip-up-pram");
        h.people[0].carry = Carry::Pram;
        frame(&mut h, &bus);
        assert_eq!(h.pax(1).unwrap().seat, Some(0));
        assert!(h.tip_up_held.is_empty());
    }

    #[test]
    fn nowhere_else_to_go_keeps_them_seated_until_there_is() {
        let (mut h, bus) = tip_up_bus("tip-up-full");
        h.seats.insert(bus.id, vec![true, true, true]);
        frame(&mut h, &bus);
        assert_eq!(h.pax(1).unwrap().seat, Some(0), "nobody is put off");
        assert!(h.tip_up_held.is_empty());
        // a seat comes free: they move then
        h.free_seat(bus.id, 1);
        frame(&mut h, &bus);
        assert_eq!(h.pax(1).unwrap().seat, Some(1));
        assert_eq!(h.tip_up_held[&bus.id], [0]);
    }
}
