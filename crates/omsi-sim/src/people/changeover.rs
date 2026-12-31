//! The passengers of a bus that has broken down: they grumble while it stands, and go over to
//! the bus sent in its place.

use super::*;

impl PeopleSim {
    /// Somebody aboard the player's bus has a word about the long wait. False when nobody is.
    pub fn grumble_about_the_wait(&mut self) -> bool {
        let aboard = |h: &Person| matches!(h.place, Place::Bus(BusId::Player, _));
        let riders: Vec<usize> = (0..self.people.len())
            .filter(|&i| aboard(&self.people[i]) && self.pax(i).is_some())
            .collect();
        if riders.is_empty() {
            return false;
        }
        let i = riders[self.rand() as usize % riders.len()];
        let k = 1 + self.rand() % 2;
        self.say_ex(i, &format!("TooLate_{k}"), true);
        true
    }

    /// Whoever rode in the placed bus `old_uid` rides in the player's, which has just taken
    /// its place and is of the same type: each keeps their seat and where they are going.
    pub fn riders_change_over(&mut self, old_uid: u64) {
        let cabin = self.seats.get(&BusId::Player).map(|s| s.len());
        let old = BusId::Ai(placed_bus_id(old_uid));
        let same = self.seats.get(&old).map(|s| s.len()) == cabin;
        if same {
            self.remap_bus(old, BusId::Player);
        }
    }
}
