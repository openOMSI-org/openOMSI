use glam::{DVec3, Vec3};

use crate::traffic_dirt::{BodyKin, deposit_from, emitter_heavy, tail_behind};

fn bus(key: u64, pos: DVec3, speed: f32) -> BodyKin {
    BodyKin {
        key,
        pos,
        right: Vec3::X,
        forward: Vec3::Y,
        vel: Vec3::Y * speed,
        speed: speed.abs(),
        half_w: 1.25,
        half_l: 6.0,
        height: 3.0,
        heavy: emitter_heavy(1.25, 3.0, 12_000.0, false),
        rate: 1.0,
        ..Default::default()
    }
}

fn car(key: u64, pos: DVec3, speed: f32) -> BodyKin {
    BodyKin {
        key,
        pos,
        right: Vec3::X,
        forward: Vec3::Y,
        vel: Vec3::Y * speed,
        speed: speed.abs(),
        half_w: 0.9,
        half_l: 2.2,
        height: 1.5,
        heavy: emitter_heavy(0.9, 1.5, 1_300.0, false),
        rate: 1.0,
        ..Default::default()
    }
}

#[test]
fn following_a_truck_dirties_front_more_than_a_car() {
    let rx = bus(0, DVec3::ZERO, 13.9);
    let mut lead_car = car(1, DVec3::new(0.0, 18.2, 0.0), 13.9);
    lead_car.wet_road = 1.0;
    let mut lead_truck = bus(2, DVec3::new(0.0, 22.0, 0.0), 13.9);
    lead_truck.wet_road = 1.0;
    let from_car = deposit_from(&rx, &lead_car, Vec3::ZERO);
    let from_truck = deposit_from(&rx, &lead_truck, Vec3::ZERO);
    assert!(from_car.front > 0.0 && from_truck.front > from_car.front);
    assert!(from_truck.wetting > 0.5);
}

#[test]
fn passing_and_oncoming_traffic_splash_only_the_exposed_side() {
    let rx = bus(0, DVec3::ZERO, 10.0);
    let mut left_pass = car(1, DVec3::new(-3.2, 0.0, 0.0), 16.0);
    left_pass.wet_road = 1.0;
    let hit_l = deposit_from(&rx, &left_pass, Vec3::ZERO);
    assert!(hit_l.left > 0.0 && hit_l.right == 0.0);

    let mut right_oncoming = car(2, DVec3::new(3.2, 0.0, 0.0), 14.0);
    right_oncoming.forward = -Vec3::Y;
    right_oncoming.vel = -Vec3::Y * 14.0;
    right_oncoming.wet_road = 1.0;
    let hit_r = deposit_from(&rx, &right_oncoming, Vec3::ZERO);
    assert!(hit_r.right > 0.0 && hit_r.left == 0.0);
}

#[test]
fn stationary_bus_is_splashed_and_puddles_intensify_it() {
    let rx = bus(0, DVec3::ZERO, 0.0);
    let mut dry_wet = car(1, DVec3::new(-3.1, 0.0, 0.0), 13.9);
    dry_wet.wet_road = 1.0;
    let mut puddle_car = dry_wet;
    puddle_car.puddle_r = 1.0;
    let plain = deposit_from(&rx, &dry_wet, Vec3::ZERO);
    let puddle = deposit_from(&rx, &puddle_car, Vec3::ZERO);
    assert!(plain.left > 0.0 && plain.right == 0.0);
    assert!(puddle.left > plain.left * 3.0);
}

#[test]
fn winter_mud_and_dry_dust_have_distinct_composition() {
    let rx = bus(0, DVec3::ZERO, 12.0);
    let mut em = bus(1, DVec3::new(0.0, 22.0, 0.0), 12.0);
    em.snowy = 1.0;
    let slush = deposit_from(&rx, &em, Vec3::ZERO);
    assert!(slush.front > 0.0 && slush.slush > 0.9 && slush.mud < 0.05);

    em.snowy = 0.0;
    em.wet_road = 0.6;
    em.offroad = 1.0;
    let mud = deposit_from(&rx, &em, Vec3::ZERO);
    assert!(mud.front > 0.0 && mud.mud > 0.6 && mud.slush < 0.05);

    em.wet_road = 0.0;
    em.wet_ground = 0.0;
    em.offroad = 1.0;
    em.dust = 1.0;
    let dry_dirt = deposit_from(&rx, &em, Vec3::ZERO);
    assert!(dry_dirt.dust > 0.0 && dry_dirt.mud == 0.0 && dry_dirt.wetting == 0.0);

    em.offroad = 0.0;
    em.dust = 0.8;
    let dust = deposit_from(&rx, &em, Vec3::ZERO);
    assert!(dust.dust > 0.0 && dust.wetting == 0.0);
}

#[test]
fn vertical_gap_and_self_key_and_crosswind_behave_physically() {
    let rx = bus(0, DVec3::ZERO, 13.9);
    let mut self_em = bus(0, DVec3::ZERO, 13.9);
    self_em.wet_road = 1.0;
    assert!(!deposit_from(&rx, &self_em, Vec3::ZERO).any());

    let mut bridge = car(1, DVec3::new(0.0, 18.0, 6.0), 13.9);
    bridge.wet_road = 1.0;
    assert!(!deposit_from(&rx, &bridge, Vec3::ZERO).any());

    let mut offset_em = car(2, DVec3::new(-3.0, 22.0, 0.0), 13.9);
    offset_em.wet_road = 1.0;
    let calm = deposit_from(&rx, &offset_em, Vec3::ZERO);
    let crosswind = deposit_from(&rx, &offset_em, Vec3::X * 2.1);
    assert!(crosswind.front > calm.front);

    let mut rev_em = car(3, DVec3::new(0.0, -18.2, 0.0), 13.9);
    rev_em.vel = -Vec3::Y * 13.9;
    rev_em.wet_road = 1.0;
    let mut follower = bus(0, DVec3::ZERO, 13.9);
    follower.forward = -Vec3::Y;
    follower.right = -Vec3::X;
    follower.vel = -Vec3::Y * 13.9;
    assert!(deposit_from(&follower, &rev_em, Vec3::ZERO).front > 0.0);
    rev_em.vel = Vec3::Y * 13.9;
    assert!(!deposit_from(&follower, &rev_em, Vec3::ZERO).any());
}

#[test]
fn the_step_takes_in_all_the_time_in_a_few_frames() {
    for fps in [20.0f32, 31.0, 60.0, 144.0, 400.0] {
        let (mut wait, mut taken, mut steps) = (0.0f32, 0.0f32, 0);
        for _ in 0..(10.0 * fps) as u32 {
            let t = crate::traffic_dirt::due(&mut wait, 1.0 / fps);
            taken += t;
            steps += i32::from(t > 0.0);
        }
        assert!((taken + wait - 10.0).abs() < 0.01, "{fps} FPS: {taken}");
        assert!((25..=40).contains(&steps), "{fps} FPS: {steps}");
        assert_eq!(crate::traffic_dirt::due(&mut 0.0, 0.0), 0.0);
    }
}

#[test]
fn a_dirt_track_that_gets_wet_is_still_a_dirt_track() {
    for s in [1u8, 3, 4, 5] {
        let wet = crate::traffic_dirt::surface_offroad(Some(s | 0x20));
        assert_eq!(wet, crate::traffic_dirt::surface_offroad(Some(s)));
    }
    assert_eq!(crate::traffic_dirt::surface_offroad(Some(0x23)), 1.0);
}

#[test]
fn an_articulated_bus_sprays_from_the_back_of_its_last_section() {
    let at = DVec3::new(0.0, 100.0, 0.0);
    let rear = (at - DVec3::new(0.0, 10.0, 0.0), Vec3::Y, 4.0);
    let tail = tail_behind(at, Vec3::Y, 6.0, [rear].into_iter());
    assert!((tail - 8.0).abs() < 1e-4, "{tail}");
    assert_eq!(tail_behind(at, Vec3::Y, 6.0, std::iter::empty()), 0.0);

    let mut front = bus(1, at, 13.9);
    front.wet_road = 1.0;
    let mut whole = front;
    whole.tail = tail;
    let behind = |gap: f64| car(0, at - DVec3::new(0.0, 14.0 + 2.2 + gap, 0.0), 13.9);
    let near = deposit_from(&behind(3.0), &whole, Vec3::ZERO).front;
    assert!(near > deposit_from(&behind(3.0), &front, Vec3::ZERO).front * 1.2);

    (front.vel, whole.vel) = (-front.vel, -whole.vel);
    let ahead = car(0, at + DVec3::new(0.0, 12.0, 0.0), 0.0);
    assert_eq!(
        deposit_from(&ahead, &whole, Vec3::ZERO),
        deposit_from(&ahead, &front, Vec3::ZERO)
    );
}
