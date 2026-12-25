use super::super::tests::walker_remote;
use super::*;
use omsi_net::FLAG_VEHICLE;
use std::sync::Arc;

const DT: f32 = 1.0 / 30.0;

thread_local! {
    pub(super) static BODIES_BUILT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// One player's game: their session, their bus and their copy of the other's.
struct Side {
    lan: LanSession,
    game: LanGame,
    bus: VehicleInstance,
    on: bool,
    /// Added to the speed told to the others (km/h).
    boast: f32,
}

impl Side {
    fn new(lan: LanSession, y: f64) -> Side {
        let mut game = LanGame::default();
        let mut bus = walker_remote(&mut game, &Pose::default()).vehicle;
        fit(&mut bus);
        bus.position = DVec3::new(0.0, y, 0.0);
        bus.enable_rigid_body();
        Side {
            lan,
            game,
            bus,
            on: true,
            boast: 0.0,
        }
    }

    fn pose(&self) -> Pose {
        Pose {
            bus: "Vehicles/test.bus".into(),
            flags: FLAG_VEHICLE,
            x: self.bus.position.x,
            y: self.bus.position.y,
            z: self.bus.position.z,
            heading: self.bus.heading as f32,
            speed_kmh: self.bus.physics.speed * 3.6 + self.boast,
            rear: self
                .bus
                .trailers
                .iter()
                .map(|t| omsi_net::PartPose {
                    x: t.position.x,
                    y: t.position.y,
                    z: t.position.z,
                    heading: t.heading as f32,
                })
                .collect(),
            ..Default::default()
        }
    }

    fn frame(&mut self) {
        self.bus.update(DT);
        let mut mine = self.pose();
        mine.collisions = self.game.collisions.guard(self.on, Some(&self.bus), 1, DT);
        tell_hits(&mut self.lan, &mut self.game, Some(&mut self.bus), DT);
        self.lan.tick(DT, &mine);
        let states: Vec<Pose> = self
            .lan
            .peers()
            .filter(|p| p.has_pose)
            .map(|p| p.pose.clone())
            .collect();
        for pose in states {
            if !self.game.remotes.contains_key(&pose.id) {
                let mut rv = walker_remote(&mut self.game, &pose);
                fit(&mut rv.vehicle);
                if !pose.rear.is_empty() {
                    articulate(&mut rv.vehicle);
                }
                self.game.remotes.insert(pose.id, rv);
            }
            let rv = self.game.remotes.get_mut(&pose.id).unwrap();
            rv.vehicle.position = DVec3::new(pose.x, pose.y, pose.z);
            rv.vehicle.heading = pose.heading as f64;
            for (t, rear) in rv.vehicle.trailers.iter_mut().zip(&pose.rear) {
                let at = DVec3::new(rear.x, rear.y, rear.z);
                t.set_remote_pose(at, rear.heading as f64, at);
            }
            rv.last = pose;
        }
        step(&self.lan, &mut self.game, Some(&mut self.bus), DT);
        for (from, text) in self.lan.take_commands() {
            assert!(on_command(&mut self.game, Some(&mut self.bus), from, &text));
        }
    }

    fn copy(&self) -> &VehicleInstance {
        &self.game.remotes.values().next().unwrap().vehicle
    }
}

fn fit(v: &mut VehicleInstance) {
    let mut ty = (*v.ty).clone();
    ty.def.bounding_box = Some([2.5, 12.0, 3.0, 0.0, 0.0, 1.5]);
    ty.def.mass = 10.0;
    ty.def.moment_of_inertia = [600.0, 90.0, 400.0];
    ty.def.cog_height = 1.2;
    for axle in &mut ty.def.axles {
        (axle.max_width, axle.min_width, axle.wheel_diameter) = (2.4, 1.76, 0.94);
        (axle.spring, axle.damper, axle.max_force) = (260.0, 20.0, 110.0);
    }
    v.ty = Arc::new(ty);
    v.physics.mass_kg = 10_000.0;
}

/// A rear section behind `v`, its middle 12 m behind the front one's.
fn articulate(v: &mut VehicleInstance) {
    let mut ty = (*v.ty).clone();
    let joint = |y| Some(omsi_vehicle::vehicle::Coupling { pos: [0.0, y, 0.3] });
    (ty.def.coupling_front, ty.def.coupling_back) = (joint(6.0), joint(-6.0));
    v.ty = Arc::new(ty);
    v.attach_trailer(v.ty.clone());
}

fn two(apart: f64) -> (Side, Side) {
    let world = omsi_net::WorldInfo::default();
    let host = LanSession::host(0, "a", world.clone(), true).unwrap();
    let at = std::net::SocketAddr::from(([127, 0, 0, 1], host.local_addr().unwrap().port()));
    let join = LanSession::join_addr(vec![at], None, "b", world).unwrap();
    (Side::new(host, 0.0), Side::new(join, apart))
}

fn run(a: &mut Side, b: &mut Side, seconds: f32) {
    for _ in 0..(seconds / DT) as usize {
        a.frame();
        b.frame();
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_crash_harms_both_buses_once_and_throws_the_struck_one() {
    let (mut a, mut b) = two(20.0);
    run(&mut a, &mut b, GRACE + 2.0);
    assert!(a.game.collisions.take_began() && !a.game.collisions.take_began());
    a.bus.set_speed(12.0);
    let (mut thrown, mut blameless) = (0.0f32, false);
    for _ in 0..90 {
        run(&mut a, &mut b, DT * 1.5);
        thrown = thrown.max(b.bus.physics.speed);
        blameless |= b.bus.blameless();
        assert!(!a.bus.blameless());
    }
    assert!(blameless && !b.bus.blameless());
    assert_eq!((a.bus.crashes, b.bus.crashes), (1, 1));
    // (the one run into takes three times as much, in both games)
    for (striker, struck) in [(&a.bus, a.copy()), (b.copy(), &b.bus), (&a.bus, &b.bus)] {
        let ratio = struck.last_impact / striker.last_impact;
        assert!((ratio - 3.0).abs() < 0.3, "{ratio}");
        assert!(striker.last_impact > 10_000.0);
    }
    assert!(b.bus.host.coll_pos[1] < -5.9, "{:?}", b.bus.host.coll_pos);
    assert!(thrown > 2.0, "{thrown}");
    assert!(b.bus.position.y > 20.2, "{}", b.bus.position);
    assert_eq!((a.copy().crashes, b.copy().crashes), (1, 1));
    assert!(b.bus.has_damage() && a.copy().has_damage() && b.copy().has_damage());
    b.bus.repair();
    run(&mut a, &mut b, 1.0);
    assert!(!a.copy().has_damage() && b.copy().has_damage());
}

#[test]
fn two_that_meet_head_on_are_hurt_alike() {
    let (mut a, mut b) = two(40.0);
    b.bus.heading = 180.0;
    b.bus.enable_rigid_body();
    run(&mut a, &mut b, GRACE + 2.0);
    a.bus.set_speed(8.0);
    b.bus.set_speed(8.0);
    for _ in 0..120 {
        run(&mut a, &mut b, DT * 1.5);
        assert!(a.bus.physics.speed.abs().max(b.bus.physics.speed.abs()) < 8.5);
        assert!(!a.bus.blameless() && !b.bus.blameless());
    }
    assert_eq!((a.bus.crashes, b.bus.crashes), (1, 1));
    let ratio = a.bus.last_impact / b.bus.last_impact;
    assert!((0.7..1.4).contains(&ratio), "{ratio}");
    assert!(a.bus.position.y < b.bus.position.y);
}

#[test]
fn a_bus_that_has_just_appeared_or_does_not_want_it_is_driven_through() {
    for wants in [true, false] {
        let (mut a, mut b) = two(20.0);
        b.on = false;
        run(&mut a, &mut b, GRACE + 1.0);
        b.on = wants;
        a.bus.set_speed(12.0);
        run(&mut a, &mut b, 3.0);
        assert_eq!((a.bus.crashes, b.bus.crashes), (0, 0), "{wants}");
        assert!(a.bus.position.y > 20.0, "{}", a.bus.position);
        assert!(a.game.remotes.len() == 1 && b.game.remotes.len() == 1);
    }
}

#[test]
fn switched_off_in_the_grace_or_with_nobody_willing_no_boxes_are_built_or_kept() {
    let built = |a: &mut Side, b: &mut Side, seconds| {
        let before = BODIES_BUILT.get();
        run(a, b, seconds);
        BODIES_BUILT.get() - before
    };
    let (mut a, mut b) = two(20.0);
    a.on = false;
    assert_eq!(built(&mut a, &mut b, GRACE + 1.0), 0);
    a.on = true;
    assert_eq!(built(&mut a, &mut b, GRACE - 1.0), 0);
    assert!(built(&mut a, &mut b, 2.0) > 0);
    assert!(!a.bus.peers.boxes.is_empty() && !a.game.collisions.pairs.is_empty());
    a.on = false;
    a.bus.peers.settled.push(7);
    a.frame();
    assert!(a.bus.peers.boxes.is_empty() && a.bus.peers.settled.is_empty());
    assert!(a.game.collisions.pairs.is_empty());
    run(&mut a, &mut b, 0.5);
    assert_eq!(built(&mut a, &mut b, 1.0), 0);
}

#[test]
fn the_grace_starts_anew_after_a_teleport_a_new_session_or_switching_it_on() {
    let mut game = LanGame::default();
    let mut bus = walker_remote(&mut game, &Pose::default()).vehicle;
    let mut c = Collisions::default();
    let wait = |c: &mut Collisions, bus: &VehicleInstance, welcome| {
        (0..2000)
            .take_while(|_| !c.guard(true, Some(bus), welcome, 0.1))
            .count() as f32
            * 0.1
    };
    assert!((wait(&mut c, &bus, 1) - GRACE).abs() < 0.2);
    bus.set_speed(20.0);
    bus.position.y += 3.0;
    assert!(c.guard(true, Some(&bus), 1, 0.1));
    bus.position.x += 50.0;
    assert!((wait(&mut c, &bus, 1) - GRACE).abs() < 0.2);
    assert!((wait(&mut c, &bus, 2) - GRACE).abs() < 0.2);
    assert!(!c.guard(false, Some(&bus), 2, 0.1));
    assert!((wait(&mut c, &bus, 2) - GRACE).abs() < 0.2);
}

#[test]
fn buses_inside_each_other_meet_only_once_they_were_apart() {
    let mut pair = Pair::default();
    for (gap, solid) in [
        (-2.0, false),
        (-0.1, false),
        (0.3, false),
        (0.6, true),
        (0.1, true),
        (-0.3, true),
        (-1.5, false),
        (-0.1, false),
        (0.6, true),
    ] {
        pair.step(gap, 5.0, DT);
        assert_eq!(pair.solid, solid, "{gap}");
    }
}

#[test]
fn a_blow_that_cannot_be_is_not_taken() {
    let (mut a, mut b) = two(20.0);
    // (it will pass beside `a`: head-on it hits `a` while the copy lags on a busy machine)
    b.bus.position.x = 4.0;
    b.bus.enable_rigid_body();
    run(&mut a, &mut b, GRACE + 2.0);
    let id = *a.game.remotes.keys().next().unwrap();
    for text in [
        "bump",
        "bump 0 -6 1 0 1 10",
        "bump 0 -6 1 0 1 NaN 0 100000",
        "bump 0 -6 1 0 0 10 0 100000",
        "bump 0 -6 1 0 1 4000 0 100000",
        "bump 0 -6 1 0 1 10 -900 100000",
        // (8 m away at walking pace)
        "bump 0 -6 1 0 1 2 0 100000",
    ] {
        on_command(&mut a.game, Some(&mut a.bus), id, text);
        assert_eq!(a.bus.crashes, 0, "{text}");
    }
    let hit = |a: &mut Side, id: u32, text: &str| {
        on_command(&mut a.game, Some(&mut a.bus), id, text);
        a.bus.crashes
    };
    let far = "bump 0 6 1 0 -1 40 0 1000000";
    assert_eq!(hit(&mut a, id, far), 0, "8 m away, both standing");
    b.boast = 140.0;
    run(&mut a, &mut b, 2.0);
    assert_eq!(hit(&mut a, id, far), 0, "it says it is fast and stands");
    b.boast = 0.0;
    run(&mut a, &mut b, 10.0);
    b.bus.heading = 180.0;
    b.bus.enable_rigid_body();
    b.bus.set_speed(12.0);
    while a.copy().position.y > 16.0 {
        run(&mut a, &mut b, DT * 1.5);
    }
    assert_eq!(hit(&mut a, id + 7, far), 0, "nobody we know");
    assert_eq!(hit(&mut a, id, "bump 0 6 1 0 -1 40 40 1000000"), 1);
    let most = crash_energy(at_most(12.5), 10_000.0, 10_000.0) * 1.5;
    assert!(a.bus.last_impact <= most, "{}", a.bus.last_impact);
    a.bus.update(DT);
    let thrown = a.bus.physics.speed.abs();
    assert!(thrown > 2.0 && thrown < 12.0, "{thrown}");
}

/// `a` stands across the rear section of `b`'s articulated bus, `x` beside it.
fn beside_a_rear_section(x: f64) -> (Side, Side) {
    let (mut a, mut b) = two(20.0);
    articulate(&mut b.bus);
    a.bus.position = DVec3::new(x, 7.0, 0.0);
    a.bus.heading = 90.0;
    a.bus.enable_rigid_body();
    run(&mut a, &mut b, GRACE + 2.0);
    (a, b)
}

#[test]
fn a_crash_with_the_rear_section_alone_harms_that_one_in_both_games() {
    let (mut a, mut b) = beside_a_rear_section(-20.0);
    a.bus.set_speed(12.0);
    let start = b.bus.trailers[0].position.x;
    run(&mut a, &mut b, 3.0);
    assert_eq!((a.bus.crashes, b.bus.crashes), (1, 1));
    assert!(b.bus.last_impact > 2.5 * a.bus.last_impact);
    let (rear, front) = (b.bus.trailers[0].position.x - start, b.bus.position.x);
    assert!(rear > 0.3 && front.abs() < rear, "{rear} {front}");
    let copy = &mut a.game.remotes.values_mut().next().unwrap().vehicle;
    for bus in [&mut b.bus, copy] {
        assert!(bus.has_damage());
        bus.detach_last_trailer();
        assert!(!bus.has_damage(), "the front section is whole");
    }
}

#[test]
fn a_rear_section_inside_another_bus_when_the_grace_ends_does_not_crash() {
    let (mut a, mut b) = beside_a_rear_section(0.0);
    assert!(b.bus.peers.boxes.is_empty() && a.bus.peers.boxes.is_empty());
    b.bus.set_speed(6.0);
    run(&mut a, &mut b, 3.0);
    assert_eq!((a.bus.crashes, b.bus.crashes), (0, 0));
}

#[test]
fn a_standing_bus_that_says_it_is_fast_lands_no_blow_from_close_by() {
    let (mut a, mut b) = two(13.5);
    b.boast = 140.0;
    run(&mut a, &mut b, GRACE + 2.0);
    let id = *a.game.remotes.keys().next().unwrap();
    assert!(a.game.collisions.pairs[&id].solid);
    let text = "bump 0 6 1 0 -1 40 0 1000000";
    on_command(&mut a.game, Some(&mut a.bus), id, text);
    a.bus.update(DT);
    assert!(a.bus.crashes == 0 && a.bus.physics.speed.abs() < 0.1);
}

#[test]
fn a_bus_that_speeds_up_from_a_stand_is_seen_as_fast_as_it_is() {
    let (start, pull) = (Instant::now(), 2.5f32);
    let mut history = VecDeque::new();
    let mut pair = Pair::default();
    // (it sends five places a second while it stands, then twenty)
    let times = (0..12).map(|k| k as f32 * 0.2 - 2.4);
    for t in times.chain((0..100).map(|k| k as f32 * 0.05)) {
        let driven = t.max(0.0);
        let pose = Pose {
            y: (0.5 * pull * driven * driven) as f64,
            ..Default::default()
        };
        if history.len() >= 12 {
            history.pop_front();
        }
        history.push_back((start + Duration::from_secs_f32(t + 3.0), pose));
        pair.watch(0.0, pull * driven, moved(&history), 0.05);
        let hits_at = pull * (driven + 0.05);
        assert!(
            at_most(pair.seen) >= hits_at,
            "{t}: {} {hits_at}",
            pair.seen
        );
    }
}
