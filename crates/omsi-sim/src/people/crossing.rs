//! The way a wheelchair user takes over a ramp or lift: waiting clear of it, on to the
//! platform (or the foot of the ramp) in the middle of the doorway, carried with the
//! platform, and straight on into the saloon - the same in reverse getting off. The path
//! network's door points stand at the leaves, where a chair went through them.

use super::access::{AccessPhase, CROSSING_STOP_SPEED};
use super::access_signals::LiftAt;
use super::entry_doors::{door_point_open, in_doorway};
use super::ramp_doors::crossing_system;
use super::*;

/// How far out of the doorway they wait for the ramp or lift, clear of where it comes
/// down (m).
const WAIT_OUT: f32 = 2.1;
/// From one waiting wheelchair to the next, in a row along the bus (m).
const WAIT_APART: f32 = 1.2;
/// The foot of a ramp, and the middle of a platform whose mesh is not known, out of the
/// doorway (m).
const RAMP_FOOT: f32 = 0.9;
const DECK_OUT: f32 = 0.5;
/// Straight on into the saloon this far before turning to anywhere (m).
const WAY_IN: f32 = 0.9;
/// This far from the doorway, its door and the platform concern them no more (m).
const NEAR_DOOR: f32 = 2.2;

/// The spots of a crossing, in the cabin's frame.
#[derive(Debug, Clone, Copy)]
pub(super) struct Way {
    /// Where they wait outside.
    pub wait: Vec3,
    /// The middle of the lift's platform, or the foot of the ramp.
    pub start: Vec3,
    /// The middle of the doorway, and inside it.
    pub sill: Vec3,
    pub inner: Vec3,
}

/// The door of bus `bn` at path point `point`.
fn door_at(bn: &BusNow, point: usize) -> Option<&Door> {
    let mut doors = bn.cabin.entries.iter().chain(&bn.cabin.exits);
    doors.find(|d| d.point == Some(point))
}

impl PeopleSim {
    /// The way passenger `i` crosses `bn`'s ramp or lift; none for anybody else, or where
    /// the bus is boarded step-free.
    pub(super) fn access_way(&self, i: usize, bn: &BusNow) -> Option<Way> {
        if !self.wheelchair(i) {
            return None;
        }
        let system = self.crossing_system_of(i, bn);
        if !system.needs_ready() {
            return None;
        }
        let point = self.access_door_point_of(i, bn)?;
        let door = door_at(bn, point)?;
        let doors = bn.cabin.entries.iter().chain(&bn.cabin.exits);
        let (lo, hi) = doors
            .filter(|d| in_doorway(bn, point, d))
            .fold((door.inside.y, door.inside.y), |(lo, hi), d| {
                (lo.min(d.inside.y), hi.max(d.inside.y))
            });
        let sill = Vec3::new(door.inside.x, (lo + hi) * 0.5, door.inside.z);
        let out = |far: f32| sill + Vec3::X * (door.side * far);
        let start = if system == RampMode::Lift {
            let place = &bn.cabin.access_signals.lift_place;
            let deck = bn
                .ramp_anchor
                .zip(place.platform_at.or(place.at))
                .map(|(anchor, at)| (anchor.transform_point3(at).x - sill.x) * door.side)
                .filter(|far| (0.15..1.5).contains(far));
            out(deck.unwrap_or(DECK_OUT))
        } else {
            out(RAMP_FOOT)
        };
        Some(Way {
            wait: out(WAIT_OUT),
            start,
            sill,
            inner: out(-WAY_IN),
        })
    }

    /// Where passenger `i` heads for outside `bn` in place of its door point: on to the
    /// platform or ramp once they may cross, else to wait clear of it.
    pub(super) fn aim_at_way(&mut self, i: usize, bn: &BusNow) {
        if self.pax(i).unwrap().inside.is_some() {
            return;
        }
        let Some(way) = self.access_way(i, bn) else {
            return;
        };
        let to = if self.access_board_ready(i, bn) {
            way.start
        } else {
            let ahead = self.wheelchairs_ahead(i, bn).count();
            way.wait - Vec3::Y * (WAIT_APART * ahead as f32)
        };
        let p = self.pax_mut(i).unwrap();
        p.target = to.as_dvec3();
        p.target_bus = true;
    }

    /// The way to the bus (world) for a wheelchair user in the row before its ramp or lift:
    /// each goes right to their own place there and turns to the bus.
    pub(super) fn waits_in_row(&self, i: usize, bn: Option<&BusNow>) -> Option<DVec2> {
        let p = self.pax(i)?;
        if p.access_phase != AccessPhase::WaitingRampBoard || p.inside.is_some() {
            return None;
        }
        let bn = bn?;
        let way = self.access_way(i, bn)?;
        Some((bn.world(way.sill) - bn.world(way.wait)).truncate())
    }

    /// Passenger `i` stands on the platform or at the foot of the ramp, in `bn`'s frame by
    /// now: the way in from there, and the path point it leads to. The lift takes hold of
    /// them.
    pub(super) fn way_in(&mut self, i: usize, bn: &BusNow) {
        self.capture_platform(i, bn);
        let Some(way) = self.access_way(i, bn) else {
            return;
        };
        let ramp = self.crossing_system_of(i, bn) == RampMode::Ramp;
        let all = bn.cabin.all_points();
        let p = self.pax_mut(i).unwrap();
        p.access_via.clear();
        let on_path = !p.access_path.is_empty();
        if ramp || on_path {
            p.access_via.push(way.sill.as_dvec3());
        }
        if on_path {
            // (the bay's own path from there, its door point passed)
            p.pt = Some(p.access_path.remove(0));
            p.access_step = 1;
        } else {
            p.access_via.push(way.inner.as_dvec3());
            p.pt = bn
                .cabin
                .omsi_nearest(way.inner, &all, false, false, None, None);
        }
    }

    /// A wheelchair user is not led back out to a door on the way to their place, where its
    /// point is the nearest one level with it (the stock MAN's aisle lies a hair above).
    pub(super) fn not_back_to_the_door(&mut self, i: usize, bn: &BusNow) {
        let p = self.pax(i).unwrap();
        let door = |point: usize| door_at(bn, point).is_some();
        if !self.wheelchair(i) || !p.pt_target.is_some_and(door) {
            return;
        }
        let Some(seat) = p.seat.and_then(|k| bn.cabin.seats.get(k)) else {
            return;
        };
        let mut aisle = bn.cabin.all_points();
        aisle.retain(|k| !k.is_some_and(door));
        let near = (bn.cabin).omsi_nearest(seat.pos, &aisle, false, false, None, None);
        if near.is_some() {
            self.pax_mut(i).unwrap().pt_target = near;
        }
    }

    /// Passenger `i` starts out of `bn` by its ramp or lift: along the paths to their door,
    /// and from the last of them over it.
    pub(super) fn way_out(&mut self, i: usize, bn: &BusNow, world: &dyn World) {
        let Some(way) = self.access_way(i, bn) else {
            return;
        };
        let point = self.access_door_point_of(i, bn);
        let ramp = self.crossing_system_of(i, bn) == RampMode::Ramp;
        let all = bn.cabin.all_points();
        let foot = bn.world(way.start.with_z(0.0));
        let ground = world
            .walk_height_near(foot.x, foot.y, foot.z)
            .map_or(0.0, |z| bn.to_local(foot.with_z(z)).z);
        let p = self.pax_mut(i).unwrap();
        p.access_anchor = None;
        p.access_via.clear();
        if p.access_path.is_empty() {
            let here = p.pos.as_vec3();
            p.pt = bn.cabin.omsi_nearest(here, &all, false, false, None, None);
            p.pt_target = point;
            p.access_via.push(way.inner.as_dvec3());
        }
        if ramp {
            p.access_via.push(way.sill.as_dvec3());
            p.access_via.push(way.start.with_z(ground).as_dvec3());
        } else {
            p.access_via.push(way.start.as_dvec3());
        }
    }

    /// Take hold of the lift platform where they stand, so it carries them (`pax_move`).
    pub fn capture_platform(&mut self, i: usize, bn: &BusNow) {
        if self.crossing_system_of(i, bn) != RampMode::Lift {
            return;
        }
        let Some(anchor) = bn.ramp_anchor else { return };
        let p = self.pax_mut(i).unwrap();
        p.access_anchor = Some(anchor_offset(anchor, p.pos.as_vec3()));
    }

    /// The other wheelchair users waiting at the same door of `bn` who are nearer to it than
    /// passenger `i`: they go first, one at a time.
    pub(super) fn wheelchairs_ahead<'a>(
        &'a self,
        i: usize,
        bn: &'a BusNow,
    ) -> impl Iterator<Item = usize> + 'a {
        let point = self.access_door_point_of(i, bn);
        let door = point.and_then(|point| door_at(bn, point)).map(|d| d.inside);
        let far = |x: &Pax, door: Vec3| bn.to_local(x.pos).truncate().distance(door.truncate());
        let mine = door.map(|door| (door, (far(self.pax(i).unwrap(), door), i)));
        self.wheelchair_users().map(|(k, _)| k).filter(move |&k| {
            k != i
                && mine.zip(self.pax(k)).is_some_and(|((door, mine), x)| {
                    x.bus == Some(bn.id)
                        && x.inside.is_none()
                        && x.task == Task::WalkingToBus
                        && x.access_phase == AccessPhase::WaitingRampBoard
                        && self.access_door_point_of(k, bn) == point
                        && (far(x, door), k) < mine
                })
        })
    }
}

/// The next spot of the way over the ramp or lift, where that is what they walk now: in at
/// once, out from the last point of the paths.
pub(super) fn next_via(p: &Pax) -> Option<DVec3> {
    let now = match p.access_phase {
        AccessPhase::CrossingBoard => true,
        AccessPhase::CrossingAlight => p.access_path.is_empty() && p.pt == p.pt_target,
        _ => false,
    };
    now.then(|| p.access_via.first().copied()).flatten()
}

/// Whether a crossing on bus `bn` must stop where it is: the bus moving, or - at the
/// doorway - its door shut again or the lift platform not yet at the end the crossing is
/// headed for. It goes on when all are safe, from the same spot; nobody is teleported and
/// nobody walks on air. Anybody not crossing walks on, the bus moving or not.
pub fn crossing_held(p: &Pax, bn: &BusNow) -> bool {
    let boarding = p.access_phase == AccessPhase::CrossingBoard;
    if !boarding && p.access_phase != AccessPhase::CrossingAlight {
        return false;
    }
    if bn.speed.abs() > CROSSING_STOP_SPEED {
        return true;
    }
    // the door crossed by, by its point where known (the entry-only
    // front lift door alighting as well as boarding), else by its index
    let point = p
        .access_door_point
        .or_else(|| bn.cabin.accessible_door_point(p.seat))
        .or_else(|| {
            let d = p.access_door?;
            let doors = &bn.cabin;
            doors.entries.get(d).or_else(|| doors.exits.get(d))?.point
        });
    let door = point.and_then(|point| door_at(bn, point));
    let within = |reach: f32| door.is_some_and(|d| p.pos.as_vec3().distance(d.inside) < reach);
    // (past the doorway a door shut behind them stops nobody)
    if !point.is_some_and(|point| door_point_open(bn, point))
        && (door.is_none() || within(NEAR_DOOR))
    {
        return true;
    }
    if crossing_system(p, bn) != RampMode::Lift {
        return false;
    }
    let Some(at) = bn.lift_at else { return false };
    let up = matches!(at, LiftAt::Up | LiftAt::Flush);
    let down = matches!(at, LiftAt::Down | LiftAt::Flush);
    if p.access_anchor.is_some() {
        // on the platform: until it is up to go in, down to go off
        return if boarding { !up } else { !down };
    }
    if !boarding && !p.access_via.is_empty() {
        // on to the platform next: only while it stands at the floor
        return p.access_via.len() == 1 && next_via(p).is_some() && !up;
    }
    if bn.ramp_anchor.is_some() {
        // (off it, in the saloon: the platform stowed behind them is no hold)
        return false;
    }
    // The platform's mesh is not known: told by the distance from the door - a platform's
    // length boarding, since the crossing begins outside the threshold.
    let on_path_start =
        boarding && p.access_step < 2 && p.seat.is_some_and(|k| bn.cabin.bay_path(k).is_some());
    let arrived = if boarding { up } else { down };
    !arrived && (on_path_start || within(if boarding { NEAR_DOOR } else { 1.1 }))
}

/// On the lift's platform they stand still and go where it goes, until it is at the end
/// they cross to; into the saloon, it lets go of them at the doorway.
pub fn follow_platform(p: &mut Pax, bn_in: Option<&BusNow>) {
    let (Some(offset), Some(bn)) = (p.access_anchor, bn_in) else {
        return;
    };
    let boarding = p.access_phase == AccessPhase::CrossingBoard;
    let door = p.access_door_point.and_then(|point| door_at(bn, point));
    let inside = door.is_some_and(|d| (d.inside.x as f64 - p.pos.x) * d.side as f64 > 0.3);
    let crossing = boarding || p.access_phase == AccessPhase::CrossingAlight;
    if !crossing || (boarding && inside) || crossing_system(p, bn) != RampMode::Lift {
        p.access_anchor = None;
        return;
    }
    let Some(anchor) = bn.ramp_anchor else { return };
    if !boarding || crossing_held(p, bn) {
        // (the bus rolling or its door shut, the platform still carries them)
        p.pos = anchored_pos(anchor, offset).as_dvec3();
    }
}

/// Where somebody stands on the lift platform, in the platform mesh's own frame:
/// the offset the platform then carries (`anchored_pos`).
pub fn anchor_offset(anchor: Mat4, pos: Vec3) -> Vec3 {
    anchor.inverse().transform_point3(pos)
}

/// Where the platform has carried that offset to, in the cabin frame.
pub fn anchored_pos(anchor: Mat4, offset: Vec3) -> Vec3 {
    anchor.transform_point3(offset)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::people::pax_stops::brt_tests::setup;

    /// The setup bus as a lift bus: the platform at the front right door (path point 0),
    /// `down` 0 at the floor (0.4 m) to 1 at the ground. Passenger 0 in a wheelchair, with a
    /// standing place at the back.
    fn lift_bus(name: &str) -> (PeopleSim, BusNow) {
        let (mut h, mut bus) = setup(name, None);
        let cabin = Arc::get_mut(&mut bus.cabin).unwrap();
        cabin.accessible = true;
        cabin.ramp_mode = RampMode::Lift;
        cabin.access_entry = Some(0);
        cabin.access_signals.lift_place.platform_at = Some(Vec3::new(1.7, 4.0, 0.4));
        cabin.seats[0].seated = false;
        cabin.seats[0].pos = Vec3::new(0.0, -4.0, 0.4);
        bus.entry_open[0] = true;
        h.people[0].carry = Carry::Wheelchair;
        h.seats.insert(bus.id, vec![true]);
        let p = h.pax_mut(0).unwrap();
        p.seat = Some(0);
        p.door = Some(0);
        p.access_door_point = Some(0);
        (h, bus)
    }

    fn platform(bus: &mut BusNow, down: f32) {
        bus.ramp_anchor = Some(Mat4::from_translation(Vec3::Z * (-0.4 * down)));
        bus.lift_at = Some(match down {
            d if d <= 0.0 => LiftAt::Up,
            d if d >= 1.0 => LiftAt::Down,
            _ => LiftAt::Moving,
        });
    }

    fn walk(h: &mut PeopleSim, bus: &BusNow, seconds: f32) {
        let ix = [(bus.id, 0)].into_iter().collect();
        let world = crate::world_data::WorldData::default();
        let buses = std::slice::from_ref(bus);
        for _ in 0..(seconds * 30.0) as usize {
            h.pax_move(0, 1.0 / 30.0, 1000.0 / 30.0, &world, buses, &ix);
        }
    }

    #[test]
    fn in_by_the_lift_in_one_go() {
        let (mut h, mut bus) = lift_bus("crossing-in");
        platform(&mut bus, 1.0);
        let ix = [(bus.id, 0)].into_iter().collect();
        let world = crate::world_data::WorldData::default();
        {
            let start = bus.world(Vec3::new(1.7, 4.0, 0.0));
            let p = h.pax_mut(0).unwrap();
            p.access_phase = AccessPhase::WaitingRampBoard;
            p.pos = start;
        }
        let way = h.access_way(0, &bus).unwrap();
        assert!((way.start - Vec3::new(1.7, 4.0, 0.4)).length() < 1e-4);
        assert!(way.wait.x > 3.0, "clear of the platform: {way:?}");
        let buses = std::slice::from_ref(&bus);
        h.set_task(0, Task::InBusToPlace, buses, &ix, &world);
        // the platform down: they stand on it, and go up with it
        for down in [1.0, 0.75, 0.5, 0.25] {
            platform(&mut bus, down);
            walk(&mut h, &bus, 1.0);
            let at = h.pax(0).unwrap().pos;
            assert!((at.x - 1.7).abs() < 0.01, "{at:?} at {down}");
            assert!((at.y - 4.0).abs() < 0.01, "{at:?} at {down}");
            assert!((at.z - 0.4 * (1.0 - down) as f64).abs() < 0.01, "{at:?}");
        }
        // up at the floor: straight in through the middle of the doorway, facing the way
        // they go
        platform(&mut bus, 0.0);
        let mut crossed = false;
        for _ in 0..60 {
            walk(&mut h, &bus, 0.1);
            let p = h.pax(0).unwrap();
            if p.pos.x > 0.4 && p.pos.x < 1.5 {
                crossed = true;
                assert!((p.pos.y - 4.0).abs() < 0.02, "{:?}", p.pos);
                assert!((p.yaw.sin() + 1.0).abs() < 0.05, "facing in, {}", p.yaw);
            }
        }
        assert!(crossed);
        // the platform stowed and the door shut behind them: on to their place all the same
        platform(&mut bus, 0.5);
        walk(&mut h, &bus, 1.0);
        bus.entry_open[0] = false;
        walk(&mut h, &bus, 12.0);
        let p = h.pax(0).unwrap();
        assert_eq!(p.st, 7, "there: {:?}", p.pos);
        assert!((p.pos.y + 4.0).abs() < 0.2, "{:?}", p.pos);
        assert!((p.pos.z - 0.4).abs() < 0.02, "{:?}", p.pos);
    }

    /// The stock MAN EN92's middle door: the only path point level with the place is the
    /// door's own leaf, a hair lower than the ones of the aisle.
    #[test]
    fn in_by_the_ramp_and_not_back_to_the_door() {
        let (mut h, mut bus) = lift_bus("crossing-ramp-in");
        let cabin = Arc::get_mut(&mut bus.cabin).unwrap();
        cabin.ramp_mode = RampMode::Ramp;
        for (k, p) in cabin.graph.points.iter_mut().enumerate() {
            p.z = if k == 0 { 0.44 } else { 0.49 };
        }
        cabin.entries[0].inside.z = 0.44;
        cabin.seats[0].pos = Vec3::new(-0.9, 3.2, 0.48);
        bus.heading = 90.0;
        bus.rot = Mat4::from_rotation_z(-std::f32::consts::FRAC_PI_2);
        let ix = [(bus.id, 0)].into_iter().collect();
        let world = crate::world_data::WorldData::default();
        let start = h.access_way(0, &bus).unwrap().start.with_z(0.15);
        h.pax_mut(0).unwrap().pos = bus.world(start);
        let buses = std::slice::from_ref(&bus);
        h.set_task(0, Task::InBusToPlace, buses, &ix, &world);
        walk(&mut h, &bus, 0.7);
        for _ in 0..80 {
            walk(&mut h, &bus, 0.1);
            let p = h.pax(0).unwrap();
            assert!(p.pos.x < 0.4 || p.yaw.sin() < -0.9, "{:?} {}", p.pos, p.yaw);
        }
        let p = h.pax(0).unwrap();
        assert_eq!(p.st, 7, "there: {:?}", p.pos);
        assert!(p.pos.x < 0.4, "clear of the door: {:?}", p.pos);
    }

    #[test]
    fn out_by_the_lift_down_with_it() {
        let (mut h, mut bus) = lift_bus("crossing-out");
        platform(&mut bus, 0.0);
        {
            let id = bus.id;
            let p = h.pax_mut(0).unwrap();
            p.inside = Some(id);
            p.pos = DVec3::new(0.0, -4.0, 0.4);
            p.st = 5;
            p.access_phase = AccessPhase::CrossingAlight;
        }
        h.way_out(0, &bus, &crate::world_data::WorldData::default());
        walk(&mut h, &bus, 20.0);
        let p = h.pax(0).unwrap();
        assert_eq!(p.st, 7, "on the platform: {:?}", p.pos);
        assert!((p.pos.x - 1.7).abs() < 0.11, "{:?}", p.pos);
        for down in [0.5, 1.0] {
            platform(&mut bus, down);
            walk(&mut h, &bus, 0.5);
            let at = h.pax(0).unwrap().pos;
            assert!((at.z - 0.4 * (1.0 - down) as f64).abs() < 0.02, "{at:?}");
        }
    }

    #[test]
    fn nobody_else_stops_walking_when_the_bus_moves() {
        let (mut h, mut bus) = lift_bus("crossing-others");
        bus.speed = 8.0;
        h.people[0].carry = Carry::None;
        assert!(!crossing_held(h.pax(0).unwrap(), &bus));
        h.pax_mut(0).unwrap().access_phase = AccessPhase::CrossingBoard;
        assert!(crossing_held(h.pax(0).unwrap(), &bus));
    }

    #[test]
    fn the_nearest_wheelchair_goes_first() {
        let (mut h, mut bus) = lift_bus("crossing-queue");
        platform(&mut bus, 1.0);
        let other = lift_bus("crossing-queue-other").0.people.remove(0);
        h.people.push(other);
        for (i, x) in [(0, 3.6), (1, 3.0)] {
            let at = bus.world(Vec3::new(x, 4.0, 0.0));
            let p = h.pax_mut(i).unwrap();
            p.pos = at;
            p.task = Task::WalkingToBus;
            p.access_phase = AccessPhase::WaitingRampBoard;
        }
        assert!(!h.access_board_ready(0, &bus));
        assert!(h.access_board_ready(1, &bus));
    }
}
