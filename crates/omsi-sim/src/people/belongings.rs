//! What somebody carries or moves with ("Passengers with luggage and mobility aids"): a
//! handbag, shopping, a backpack, a briefcase, a suitcase, a cane, a rollator, a pram or a
//! wheelchair. Drawn by the view (`view_sync::people::belongings`); the simulation only
//! slows them down, keeps them from running for a bus, gives a pram or a wheelchair a
//! standing place by a door and has them press the pram button (`door_kinderwagenwunsch`).
//! A wheelchair user only boards a bus whose mod declares it accessible (`[accessible]`
//! in the `.bus` file); an undeclared bus is let go and they wait for the next one.

use super::*;

/// Seat height of the wheelchair (m): the seated pose of a wheelchair user is made for it.
pub const WHEELCHAIR_SEAT: f32 = 0.5;

/// The pram button by the doors of the stock buses (MAN SD200/SD202, NL, O305): their door
/// scripts take it only while the doors are released.
pub const PRAM_BUTTON: &str = "door_kinderwagenwunsch";

/// Seconds before somebody presses the pram button again at the same stop.
pub const PRAM_BUTTON_AGAIN: f64 = 15.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Carry {
    #[default]
    None,
    Handbag,
    ShoppingBag,
    /// A shopping bag in each hand.
    ShoppingBags,
    Backpack,
    Briefcase,
    /// A wheeled suitcase pulled along.
    Suitcase,
    Cane,
    Rollator,
    Pram,
    Wheelchair,
}

impl Carry {
    /// What person `id` carries: the same for the same id on every computer (a LAN client
    /// draws the host's people with their own), and without a draw of the simulation's
    /// random numbers.
    pub fn pick(id: u32, age: f32, child: bool) -> Carry {
        let mut h = (id as u64 ^ 0xC2B2_AE3D_27D4_EB4F).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        h ^= h >> 29;
        h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h ^= h >> 32;
        let r = (h >> 40) as f32 / (1u64 << 24) as f32;
        let table: &[(f32, Carry)] = if child {
            &[(0.35, Carry::Backpack), (0.05, Carry::ShoppingBag)]
        } else if age >= 65.0 {
            &[
                (0.10, Carry::Cane),
                (0.06, Carry::Rollator),
                (0.015, Carry::Wheelchair),
                (0.12, Carry::Handbag),
                (0.12, Carry::ShoppingBag),
                (0.04, Carry::ShoppingBags),
                (0.02, Carry::Suitcase),
            ]
        } else {
            &[
                (0.12, Carry::Handbag),
                (0.08, Carry::ShoppingBag),
                (0.03, Carry::ShoppingBags),
                (0.13, Carry::Backpack),
                (0.03, Carry::Briefcase),
                (0.025, Carry::Suitcase),
                (0.02, Carry::Cane),
                (0.005, Carry::Rollator),
                (0.02, Carry::Pram),
                (0.007, Carry::Wheelchair),
            ]
        };
        let mut x = r;
        for &(p, c) in table {
            if x < p {
                return c;
            }
            x -= p;
        }
        Carry::None
    }

    const ALL: [Carry; 10] = [
        Carry::Handbag,
        Carry::ShoppingBag,
        Carry::ShoppingBags,
        Carry::Backpack,
        Carry::Briefcase,
        Carry::Suitcase,
        Carry::Cane,
        Carry::Rollator,
        Carry::Pram,
        Carry::Wheelchair,
    ];

    /// `OMSI_PAX_CARRY`: one kind by its name, or `all` of them in turn by the id.
    fn forced(name: &str, id: u32) -> Option<Carry> {
        let name = name.trim().to_ascii_lowercase();
        if name == "all" {
            return Some(Self::ALL[id as usize % Self::ALL.len()]);
        }
        Self::ALL
            .into_iter()
            .find(|c| format!("{c:?}").eq_ignore_ascii_case(&name))
    }

    /// Their walking pace against everybody's.
    pub fn pace(self) -> f64 {
        match self {
            Carry::Rollator => 0.65,
            Carry::Cane => 0.75,
            Carry::Wheelchair => 0.8,
            Carry::Pram => 0.9,
            Carry::Suitcase => 0.92,
            Carry::ShoppingBags => 0.95,
            _ => 1.0,
        }
    }

    /// Whether they may run for a bus.
    pub fn hurries(self) -> bool {
        !matches!(
            self,
            Carry::Cane | Carry::Rollator | Carry::Pram | Carry::Wheelchair | Carry::Suitcase
        )
    }

    /// A pram or a wheelchair: a standing place by a door, the pram button pressed at the
    /// stop.
    pub fn needs_space(self) -> bool {
        matches!(self, Carry::Pram | Carry::Wheelchair)
    }

    /// Something on the floor beside or in front of them, put away (folded, parked) while
    /// they sit on a seat.
    pub fn on_floor(self) -> bool {
        matches!(
            self,
            Carry::Suitcase | Carry::Rollator | Carry::Pram | Carry::Wheelchair
        )
    }

    /// Pushing something (or in a wheelchair): they wait standing, never on a bench.
    pub fn stands(self) -> bool {
        matches!(self, Carry::Rollator | Carry::Pram | Carry::Wheelchair)
    }

    /// What a runner (put out to hurry for a bus) may carry: nothing that slows them down.
    pub fn for_runner(self) -> Carry {
        if self.hurries() { self } else { Carry::None }
    }
}

impl PeopleSim {
    /// What a person new here carries, if the setting is on.
    pub(super) fn pick_carry(&self, id: u32, ty: &HumanType, age: f32) -> Carry {
        if let Some(c) = omsi_cfg::flags::OMSI_PAX_CARRY
            .var()
            .and_then(|v| Carry::forced(&v, id))
        {
            return c;
        }
        if !self.belongings {
            return Carry::None;
        }
        let child = age < 15.0 || (ty.def.height > 0.5 && ty.def.height < 1.45);
        Carry::pick(id, age, child)
    }

    /// Passenger `i` (with a pram or a wheelchair) presses the pram button of `bus`, at most
    /// once every `PRAM_BUTTON_AGAIN` seconds; the stop button goes with it.
    pub(super) fn press_pram_button(&mut self, i: usize, bus: BusId) {
        if !self.people[i].carry.needs_space() {
            return;
        }
        let now = self.time;
        let Some(p) = self.pax_mut(i) else { return };
        if now - p.pram_pressed < PRAM_BUTTON_AGAIN {
            return;
        }
        p.pram_pressed = now;
        match bus {
            BusId::Player => self.pram_request = true,
            BusId::Ai(id) => {
                if !self.ai_pram_requests.contains(&id) {
                    self.ai_pram_requests.push(id);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn share(age: f32, child: bool, want: Carry) -> f32 {
        let n = 200_000u32;
        (0..n)
            .filter(|&id| Carry::pick(id, age, child) == want)
            .count() as f32
            / n as f32
    }

    #[test]
    fn the_same_person_carries_the_same() {
        for id in [0, 1, 77, 1 << 30, u32::MAX] {
            assert_eq!(Carry::pick(id, 40.0, false), Carry::pick(id, 40.0, false));
        }
    }

    #[test]
    fn bags_are_common_and_wheelchairs_rare() {
        assert!((share(40.0, false, Carry::Backpack) - 0.13).abs() < 0.01);
        assert!((share(40.0, false, Carry::Wheelchair) - 0.007).abs() < 0.002);
        assert!((share(40.0, false, Carry::None) - 0.533).abs() < 0.01);
        assert_eq!(share(8.0, true, Carry::Pram), 0.0);
        assert_eq!(share(8.0, true, Carry::Wheelchair), 0.0);
        assert!(share(75.0, false, Carry::Cane) > 0.08);
        assert_eq!(share(75.0, false, Carry::Pram), 0.0);
    }

    #[test]
    fn a_kind_is_forced_by_its_name() {
        assert_eq!(Carry::forced("Wheelchair", 3), Some(Carry::Wheelchair));
        assert_eq!(Carry::forced("shoppingbags", 3), Some(Carry::ShoppingBags));
        assert_eq!(Carry::forced("all", 0), Some(Carry::Handbag));
        assert_eq!(Carry::forced("all", 9), Some(Carry::Wheelchair));
        assert_eq!(Carry::forced("skateboard", 3), None);
    }

    #[test]
    fn slow_people_do_not_run() {
        for c in [
            Carry::Cane,
            Carry::Rollator,
            Carry::Pram,
            Carry::Wheelchair,
            Carry::Suitcase,
        ] {
            assert!(!c.hurries());
            assert!(c.pace() < 1.0);
            assert_eq!(c.for_runner(), Carry::None);
        }
        assert_eq!(Carry::Backpack.for_runner(), Carry::Backpack);
    }

    #[test]
    fn a_wheelchair_waits_for_a_declared_accessible_bus() {
        use crate::people::pax_stops::brt_tests::setup;
        let (mut h, mut bus) = setup("accessible", None);
        h.stops.get_mut(&42).unwrap().buses.push((bus.id, true));
        let ix = [(bus.id, 0)].into_iter().collect();
        let for_bus =
            |h: &PeopleSim, bus: &BusNow| h.bus_for(0, 42, std::slice::from_ref(bus), &ix);
        // the setup bus declares nothing: a wheelchair user lets it go...
        h.people[0].carry = Carry::Wheelchair;
        assert!(!bus.cabin.accessible);
        assert_eq!(for_bus(&h, &bus), None);
        // ...while everybody else still gets in
        h.people[0].carry = Carry::Pram;
        assert_eq!(
            for_bus(&h, &bus),
            Some((bus.id, crate::people::pax::Fit::Any))
        );
        // declared accessible (`[accessible] 1`): the wheelchair user boards
        std::sync::Arc::get_mut(&mut bus.cabin).unwrap().accessible = true;
        h.people[0].carry = Carry::Wheelchair;
        assert_eq!(
            for_bus(&h, &bus),
            Some((bus.id, crate::people::pax::Fit::Any))
        );
        // declared not accessible (`[accessible] 0`) resolves to the same refusal
        assert!(!crate::people::cabin::accessible_declared(
            [Some(false)].iter()
        ));
        assert!(!crate::people::cabin::accessible_declared([None].iter()));
        assert!(crate::people::cabin::accessible_declared(
            [Some(false), Some(true)].iter()
        ));
    }

    #[test]
    fn a_pram_presses_its_button_now_and_then() {
        use crate::people::ticket_hook_tests::{boarding, human_type};
        let ty = human_type("pram");
        let mut h = PeopleSim::new(std::path::Path::new("/nonexistent"), 200);
        h.people = vec![
            boarding(&ty, 1, Task::SittingInBus),
            boarding(&ty, 2, Task::SittingInBus),
        ];
        h.people[0].carry = Carry::Pram;
        h.people[1].carry = Carry::Backpack;
        h.time = 100.0;
        h.press_pram_button(1, BusId::Ai(7));
        assert!(
            h.ai_pram_requests.is_empty(),
            "a backpack has no button to press"
        );
        h.press_pram_button(0, BusId::Player);
        assert!(h.pram_request);
        h.pram_request = false;
        h.time += PRAM_BUTTON_AGAIN - 1.0;
        h.press_pram_button(0, BusId::Player);
        assert!(!h.pram_request, "not again so soon");
        h.time += 2.0;
        h.press_pram_button(0, BusId::Ai(7));
        assert_eq!(h.ai_pram_requests, [7]);
    }
}
