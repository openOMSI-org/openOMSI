//! What somebody carries or moves with ("Passengers with luggage and mobility aids"): a
//! handbag, shopping, a backpack, a briefcase, a suitcase, a cane, a rollator, a pram or a
//! wheelchair. Drawn by the view (`view_sync::people::belongings`); the simulation only
//! slows them down, keeps them from running for a bus, gives a pram the wheelchair bay
//! where one is declared (a wheelchair user has priority and the pram gives way) or a
//! standing place by a door, seats a rollator user with it folded away, and has a pram
//! or a wheelchair press the pram button (`door_kinderwagenwunsch`).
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
                (0.02, Carry::Rollator),
                (0.03, Carry::Wheelchair),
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
                (0.003, Carry::Rollator),
                (0.01, Carry::Pram),
                (0.02, Carry::Wheelchair),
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

    /// The number that says it to another game (`Look::carries` of omsi-net): 0 nothing, then
    /// the kinds in order. The numbers are fixed: a new kind goes at the end.
    pub fn code(self) -> u8 {
        self as u8
    }

    pub fn from_code(code: u8) -> Carry {
        let k = (code as usize).checked_sub(1);
        k.and_then(|k| Self::ALL.get(k).copied())
            .unwrap_or_default()
    }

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

    /// The floor a piece on wheels takes round its rider: how far it reaches in front
    /// of them and behind them, and half its width (m). The pushed pieces sit in front
    /// of the hands (the grips are an arm's reach ahead, the body of the piece beyond
    /// them), a suitcase trails behind, a wheelchair is round its rider. None: carried
    /// in a hand or on the back, no floor of its own.
    pub fn floor_reach(self) -> Option<(f32, f32, f32)> {
        match self {
            Carry::Pram => Some((1.15, 0.1, 0.3)),
            Carry::Rollator => Some((0.75, 0.1, 0.32)),
            Carry::Wheelchair => Some((0.55, 0.45, 0.38)),
            Carry::Suitcase => Some((0.25, 0.35, 0.25)),
            _ => None,
        }
    }
}

/// Whether the floor `carry` takes at standing place `seat`, faced the way the place
/// faces (`yaw`, degrees in the bus frame, 0 forwards), stays inside the cabin: the
/// side walls are as far out as the farthest place or door threshold, the ends a
/// little past the farthest place. A standing place can face a wall - the MAN EN92's
/// pram area has places at rot -90 and -120 against the left wall - and a pram pushed
/// in front of somebody facing it goes through the side of the bus.
fn footprint_inside(carry: Carry, seat: &Seat, yaw: f32, cabin: &Cabin) -> bool {
    let Some((front, back, half)) = carry.floor_reach() else {
        return true;
    };
    let wall = cabin
        .seats
        .iter()
        .map(|s| s.pos.x.abs())
        .chain(
            cabin
                .entries
                .iter()
                .chain(&cabin.exits)
                .map(|d| d.inside.x.abs()),
        )
        .fold(0.6f32, f32::max);
    let (mut lo_y, mut hi_y) = (f32::INFINITY, f32::NEG_INFINITY);
    for s in &cabin.seats {
        lo_y = lo_y.min(s.pos.y);
        hi_y = hi_y.max(s.pos.y);
    }
    let (sin, cos) = yaw.to_radians().sin_cos();
    let fwd = glam::Vec2::new(sin, cos);
    let right = glam::Vec2::new(cos, -sin);
    let at = seat.pos.truncate();
    [front, -back].iter().all(|&along| {
        [-half, half].iter().all(|&side| {
            let q = at + fwd * along + right * side;
            q.x.abs() <= wall && q.y >= lo_y - 0.7 && q.y <= hi_y + 0.7
        })
    })
}

/// Whether `carry` fits at standing place `seat` faced the way the place faces: what
/// the reservation of a place with room prefers (see `reserve_room`).
pub fn place_fits(carry: Carry, seat: &Seat, cabin: &Cabin) -> bool {
    !seat.seated && footprint_inside(carry, seat, seat.rot, cabin)
}

/// Whether `seat` is a standing place in the aisle, where a pram would block everybody.
pub(super) fn in_aisle(seat: &Seat) -> bool {
    !seat.seated && !seat.wheelchair && seat.pos.x.abs() <= 0.45
}

/// The places ruled out for a pram: those of `off` and the aisle.
pub(super) fn off_for_pram(places: &[Seat], off: &[bool]) -> Vec<bool> {
    (places.iter().enumerate())
        .map(|(k, s)| in_aisle(s) || off.get(k).copied().unwrap_or(false))
        .collect()
}

/// The way (radians, bus frame) somebody riding at `seat` with `carry` faces: the
/// place's own, unless that puts their pram, rollator or suitcase through the side
/// of the bus - then turned round, or along or across the saloon, whichever first
/// keeps it inside. A declared wheelchair bay keeps its facing: the mod put it
/// there, and the way in and out is declared with it.
pub fn riding_yaw(carry: Carry, seat: &Seat, cabin: &Cabin) -> f64 {
    if seat.seated || carry.floor_reach().is_none() {
        return (seat.rot as f64).to_radians();
    }
    // a wheelchair or pram rides back to the wall, facing the saloon: a
    // place whose rot faces the nearer side wall is turned round, where
    // the piece still fits that way. A rot already facing in is the mod's.
    if matches!(carry, Carry::Wheelchair | Carry::Pram)
        && seat.pos.x.abs() > 0.3
        && seat.rot.to_radians().sin() * seat.pos.x.signum() > 0.5
        && footprint_inside(carry, seat, seat.rot + 180.0, cabin)
    {
        return ((seat.rot + 180.0) as f64).to_radians();
    }
    if seat.wheelchair {
        return (seat.rot as f64).to_radians();
    }
    if footprint_inside(carry, seat, seat.rot, cabin) {
        return (seat.rot as f64).to_radians();
    }
    for yaw in [seat.rot + 180.0, 90.0, -90.0, 0.0, 180.0] {
        if footprint_inside(carry, seat, yaw, cabin) {
            return (yaw as f64).to_radians();
        }
    }
    ((seat.rot + 180.0) as f64).to_radians()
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
        // of the three, a wheelchair is the most common, then a pram, then a rollator
        assert!((share(40.0, false, Carry::Wheelchair) - 0.02).abs() < 0.003);
        assert!((share(40.0, false, Carry::Pram) - 0.01).abs() < 0.002);
        assert!((share(40.0, false, Carry::Rollator) - 0.003).abs() < 0.0015);
        assert!((share(40.0, false, Carry::Cane) - 0.02).abs() < 0.003);
        assert!((share(40.0, false, Carry::None) - 0.532).abs() < 0.01);
        assert_eq!(share(8.0, true, Carry::Pram), 0.0);
        assert_eq!(share(8.0, true, Carry::Wheelchair), 0.0);
        assert!((share(75.0, false, Carry::Wheelchair) - 0.03).abs() < 0.003);
        assert!((share(75.0, false, Carry::Rollator) - 0.02).abs() < 0.003);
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
    fn a_pram_at_a_place_facing_the_wall_turns_inwards() {
        // The MAN EN92's standing places by the middle door, as its
        // passengercabin.cfg gives them: against the left wall, two of them
        // facing it (rot -90, -120), the others across the saloon (rot 90).
        // Facing the wall, the pram in front of its rider is outside the bus.
        use crate::people::pax_stops::brt_tests::setup;
        let (mut h, mut bus) = setup("pram-wall", None);
        let cabin = Arc::get_mut(&mut bus.cabin).unwrap();
        let template = cabin.seats[0].clone();
        let place = |x: f32, y: f32, rot: f32| {
            let mut s = template.clone();
            s.pos = Vec3::new(x, y, 0.49);
            s.floor = s.pos;
            s.rot = rot;
            s.seated = false;
            s.height = 0.0;
            s.wheelchair = false;
            s
        };
        cabin.seats = vec![
            place(-0.631, 0.378, -90.0),
            place(-0.421, -0.364, 90.0),
            place(-0.893, 0.784, 90.0),
            place(-0.526, 1.083, -120.0),
        ];
        for d in cabin.entries.iter_mut().chain(&mut cabin.exits) {
            d.inside = Vec3::new(1.222, 0.007, 0.44);
        }
        let cabin = &bus.cabin;
        assert!(
            !place_fits(Carry::Pram, &cabin.seats[0], cabin),
            "facing the wall"
        );
        assert!(place_fits(Carry::Pram, &cabin.seats[1], cabin));
        assert!(place_fits(Carry::Pram, &cabin.seats[2], cabin));
        assert!(!place_fits(Carry::Pram, &cabin.seats[3], cabin));
        // turned round at the wall places: the pram across the saloon, inside
        let yaw = riding_yaw(Carry::Pram, &cabin.seats[0], cabin);
        assert!((yaw - 90f64.to_radians()).abs() < 1e-9, "{yaw}");
        let yaw = riding_yaw(Carry::Pram, &cabin.seats[3], cabin);
        assert!((yaw - 90f64.to_radians()).abs() < 1e-9, "{yaw}");
        // a wheelchair at a bay facing the wall rides back to it instead
        let mut bay = cabin.seats[0].clone();
        bay.wheelchair = true;
        let yaw = riding_yaw(Carry::Wheelchair, &bay, cabin);
        assert!((yaw - 90f64.to_radians()).abs() < 1e-9, "{yaw}");
        // a place that already fits keeps its facing, and so does a bay
        let yaw = riding_yaw(Carry::Pram, &cabin.seats[1], cabin);
        assert!((yaw - 90f64.to_radians()).abs() < 1e-9, "{yaw}");
        // the reservation prefers a place the pram fits in over the nearer
        // wall-facing one: with the nearest fitting place taken, it takes the
        // farther fitting one, not the place against the wall
        h.seats.insert(bus.id, vec![false, true, false, false]);
        assert_eq!(
            h.reserve_room(Carry::Pram, bus.id, &cabin.seats, &[], cabin),
            Some(2)
        );
    }

    #[test]
    fn a_pram_never_stands_in_the_aisle() {
        use crate::people::pax_stops::brt_tests::setup;
        let (mut h, mut bus) = setup("pram-aisle", None);
        let cabin = Arc::get_mut(&mut bus.cabin).unwrap();
        let mut aisle = cabin.seats[0].clone();
        aisle.seated = false;
        aisle.wheelchair = false;
        aisle.pos.x = 0.0;
        let mut side = aisle.clone();
        side.pos.x = -0.6;
        cabin.seats = vec![aisle, side];
        let cabin = &bus.cabin;
        let mut place = |carry| h.reserve_room(carry, bus.id, &cabin.seats, &[], cabin);
        assert_eq!(place(Carry::Pram), Some(1), "the place at the side");
        assert_eq!(place(Carry::Pram), None, "only the aisle is left");
        assert_eq!(place(Carry::Wheelchair), Some(0));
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
