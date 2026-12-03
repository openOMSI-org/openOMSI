//! A charter trip on a free drive: a group waits at a stop of its own (a stop the game puts
//! down where the launcher's map was clicked, at one of the map's stops or at any point of a
//! road) and rides the player's bus to another such stop, where all of them get off.
//!
//! The group are passengers like any other (they walk up, board, sit, get off as the
//! people's steps have them do); what is the charter's own is who stops where: the player's
//! bus takes on at the pick-up whatever its sign shows (a bus in free drive often shows
//! nothing, and a bus showing nothing takes nobody on), empties at the destination, and
//! passes every other stop on the way with its doors its own business - nobody waiting
//! elsewhere gets on and none of the group gets off early. The timetable's buses pass the
//! two charter stops by.

use super::*;

/// The two stops of a charter trip (ids of their own, below any map object's) and whether
/// it is under way: once it ended the player's bus is a free drive's bus again.
#[derive(Debug, Clone)]
pub struct CharterStops {
    pub pickup: i64,
    pub dest: i64,
    /// The destination the group rides to, as their `dest` (the destination stop's name).
    pub dest_name: String,
    pub active: bool,
}

/// The ids the charter's stops take: far below any object id of a map.
pub const CHARTER_PICKUP: i64 = -7_700_001;
pub const CHARTER_DEST: i64 = -7_700_002;

impl CharterStops {
    /// What bus `bus` does at stop `id` while the charter is under way (None: as ever).
    pub fn at_stop(&self, id: i64, bus: BusId) -> Option<AtStop> {
        if !self.active {
            return None;
        }
        match bus {
            BusId::Player if id == self.dest => Some(AtStop::Empties),
            BusId::Player if id == self.pickup => Some(AtStop::Serves),
            BusId::Player => Some(AtStop::Passes),
            _ if id == self.pickup || id == self.dest => Some(AtStop::Passes),
            _ => None,
        }
    }
}

/// The waiting places of a charter stop: rows along the kerb, the first `kerb` metres to the
/// side of `pos` (the lane's middle; to its right, or left where traffic keeps left), facing
/// the road, enough for `size` people and a few more. `ground` is the walking height at a
/// point (None where there is none: the place's own height is taken).
pub fn charter_spots(
    pos: DVec3,
    heading: f64,
    kerb: f64,
    size: usize,
    left_hand: bool,
    ground: impl Fn(f64, f64) -> Option<f64>,
) -> Vec<WaitSpot> {
    let h = heading.to_radians();
    let fwd = DVec2::new(h.sin(), h.cos());
    let side = if left_hand { -1.0 } else { 1.0 };
    let right = DVec2::new(h.cos(), -h.sin()) * side;
    // (towards the road: the stop's heading turned a quarter back)
    let face = heading - 90.0 * side;
    let n = size.max(1) + 4;
    let per_row = 12usize;
    (0..n)
        .map(|k| {
            let (row, col) = ((k / per_row) as f64, (k % per_row) as f64);
            // (from a little ahead of the stop back along the bus, where its doors are)
            let along = 4.0 - col * 0.9 - (row % 2.0) * 0.45;
            let xy = pos.truncate() + fwd * along + right * (kerb + row * 0.8);
            let z = ground(xy.x, xy.y).unwrap_or(pos.z);
            WaitSpot {
                pos: DVec3::new(xy.x, xy.y, z),
                face,
                height: 0.0,
            }
        })
        .collect()
}

impl PeopleSim {
    /// Whether stop `id` is one of the charter's (kept when the map's tiles change: no tile
    /// has it).
    pub fn is_charter_stop(&self, id: i64) -> bool {
        self.charter
            .as_ref()
            .is_some_and(|c| c.pickup == id || c.dest == id)
    }

    /// Put charter stop `id` down at `pos` (where the bus stands, the lane's middle) with
    /// heading `heading` and `size` waiting places beside it. False where the ground there is
    /// not loaded yet (asked again later).
    #[allow(clippy::too_many_arguments)]
    pub fn add_charter_stop(
        &mut self,
        world: &dyn World,
        net: Option<&Network>,
        id: i64,
        name: &str,
        pos: DVec3,
        heading: f64,
        kerb: f64,
        size: usize,
    ) -> bool {
        if self.stops.contains_key(&id) {
            return true;
        }
        if world.walk_height(pos.x, pos.y).is_none() {
            return false;
        }
        let left = LEFT_HAND.load(std::sync::atomic::Ordering::Relaxed);
        let spots = charter_spots(pos, heading, kerb, size, left, |x, y| {
            world.walk_height(x, y)
        });
        let h = heading.to_radians();
        let side = if left { -1.0 } else { 1.0 };
        let right = DVec2::new(h.cos(), -h.sin()) * side;
        let fwd = DVec2::new(h.sin(), h.cos());
        // (the stop itself a metre to the kerb of the lane's middle: a bus pulled in to the
        // kerb stands well within its box, one in the lane's middle too)
        let at = pos.truncate() + right * 1.0;
        let stop_pos = DVec3::new(at.x, at.y, pos.z);
        let g = at + right * 1.0 + fwd * 1.0;
        let gather = DVec3::new(g.x, g.y, pos.z);
        let lane = net
            .and_then(|n| {
                self.ped
                    .as_ref()
                    .and_then(|pn| pn.nearest(n, stop_pos, 15.0))
            })
            .map(|(l, s, _)| (l, s));
        let n = spots.len();
        self.stops.insert(
            id,
            PaxStop {
                name: name.to_string(),
                alias: String::new(),
                pos: stop_pos,
                heading,
                side: 0,
                gather,
                spots,
                taken: vec![false; n],
                // (nobody turns up by the stop's own numbers: the group is put there)
                enter_max: 0.0,
                enter_min: 0.0,
                length: 30.0,
                lane,
                was_near: false,
                near: false,
                clock_ms: 0.0,
                want: 0,
                factor: 1.0,
                buses: Vec::new(),
                dests: Vec::new(),
                lines: Vec::new(),
            },
        );
        if debug_pax() {
            log::info!(
                "charter stop {id} '{name}' at ({:.1}, {:.1}, {:.2}) heading {heading:.0}: {n} places",
                stop_pos.x,
                stop_pos.y,
                stop_pos.z
            );
        }
        true
    }

    /// One of the group put at a free waiting place of charter stop `id`, riding to `dest`.
    pub fn spawn_charter(&mut self, world: &dyn World, id: i64, dest: &str) -> Option<usize> {
        if self.stops.get(&id)?.taken.iter().all(|t| *t) || !self.pool_room() {
            return None;
        }
        let k = self.take_spot(id)?;
        let sp = self.stops[&id].spots[k].clone();
        let walk = 1.1 + (self.rand_f() as f32 * 2.0 - 1.0) * 0.2;
        let mut pax = Pax::new(walk, self.rand_f());
        pax.stop = Some(id);
        pax.spot = Some(k);
        pax.pos = sp.pos;
        pax.yaw = sp.face.to_radians();
        pax.dest = Some(dest.to_string());
        pax.line = None;
        pax.st = 0;
        let Some(i) = self.spawn(world, sp.pos, sp.face, State::Pax(Box::new(pax))) else {
            self.free_spot(id, k);
            return None;
        };
        let no_buses: Vec<BusNow> = Vec::new();
        let no_ix: HashMap<BusId, usize> = HashMap::new();
        self.set_task(i, Task::WalkingToBusstop, &no_buses, &no_ix, world);
        Some(i)
    }

    /// The group now: (waiting at the pick-up, riding the player's bus to `dest`).
    pub fn charter_counts(&self, pickup: i64, dest: &str) -> (usize, usize) {
        let mut waiting = 0;
        let mut aboard = 0;
        for p in &self.people {
            let State::Pax(x) = &p.state else { continue };
            if x.dest.as_deref() != Some(dest) {
                continue;
            }
            match x.inside {
                Some(BusId::Player) => aboard += 1,
                None if x.stop == Some(pickup) => waiting += 1,
                _ => {}
            }
        }
        waiting += self.handed.iter().filter(|h| h.0 == pickup).count();
        (waiting, aboard)
    }

    /// Whether charter stop `id` is in range of the player (its people are about).
    pub fn charter_stop_near(&self, id: i64) -> bool {
        self.stops.get(&id).is_some_and(|s| s.near)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trip(active: bool) -> CharterStops {
        CharterStops {
            pickup: CHARTER_PICKUP,
            dest: CHARTER_DEST,
            dest_name: "charter:B".into(),
            active,
        }
    }

    #[test]
    fn the_player_takes_on_at_the_pickup_empties_at_the_destination_and_passes_the_rest() {
        let c = trip(true);
        assert_eq!(
            c.at_stop(CHARTER_PICKUP, BusId::Player),
            Some(AtStop::Serves)
        );
        assert_eq!(
            c.at_stop(CHARTER_DEST, BusId::Player),
            Some(AtStop::Empties)
        );
        assert_eq!(c.at_stop(1234, BusId::Player), Some(AtStop::Passes));
        // (the timetable's buses leave the charter's stops alone, and their own as ever)
        assert_eq!(
            c.at_stop(CHARTER_PICKUP, BusId::Ai(7)),
            Some(AtStop::Passes)
        );
        assert_eq!(c.at_stop(1234, BusId::Ai(7)), None);
        // (over: a free drive's bus again)
        assert_eq!(trip(false).at_stop(1234, BusId::Player), None);
        assert_eq!(trip(false).at_stop(CHARTER_PICKUP, BusId::Player), None);
    }

    #[test]
    fn the_group_waits_on_the_kerb_side_facing_the_road() {
        // heading north (+y): the kerb is east (+x) where traffic keeps right, west where left
        let at = DVec3::new(100.0, 200.0, 5.0);
        let right = charter_spots(at, 0.0, 3.0, 20, false, |_, _| Some(5.2));
        assert_eq!(right.len(), 24);
        assert!(
            right
                .iter()
                .all(|s| s.pos.x >= 102.9 && (s.pos.z - 5.2).abs() < 1e-9)
        );
        assert!(right.iter().all(|s| (s.face - -90.0).abs() < 1e-9));
        let left = charter_spots(at, 0.0, 3.0, 5, true, |_, _| None);
        assert!(left.iter().all(|s| s.pos.x <= 97.1 && s.pos.z == 5.0));
        assert!(left.iter().all(|s| (s.face - 90.0).abs() < 1e-9));
        // (no two people on one place)
        for (i, a) in right.iter().enumerate() {
            for b in &right[i + 1..] {
                assert!((a.pos - b.pos).length() > 0.3);
            }
        }
    }
}
