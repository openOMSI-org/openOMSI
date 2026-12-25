//! Where a rail vehicle gets its current: the line under the pantograph, the rail beside the shoe.

use super::*;
use omsi_transit::Supply;
use omsi_vehicle::rail_spec::PowerKind;

fn vehicle(edit: impl FnOnce(&mut Vehicle)) -> VehicleInstance {
    let mut ty = (*coupling_test_type(Some(1.0))).clone();
    edit(&mut ty.def);
    VehicleInstance::new(Arc::new(ty), VehicleHost::new(Default::default()))
}

fn env(wire: Option<Supply>, third_rail: Option<Supply>) -> RailEnv {
    RailEnv {
        grade: 0.0,
        radius: f32::INFINITY,
        in_tunnel: false,
        wire,
        third_rail,
    }
}

const LIVE: Supply = Supply {
    volts: 600.0,
    nominal: 600.0,
};
const DEAD: Supply = Supply {
    volts: 0.0,
    nominal: 600.0,
};

/// On the rails a car's body meets scenery at its whole width from the top of a platform
/// up: a pole beside the track inside the body is hit, as are a buffer stop and another
/// vehicle; a platform's edge under the body, which the real car overhangs, is not.
#[test]
fn on_the_rails_the_body_hits_what_stands_beside_it_and_overhangs_a_platform() {
    let crashes = |on_rails: bool, vehicle_ahead: bool, obstacle: crate::collision::Obb| {
        let mut v = vehicle(|d| {
            d.bounding_box = Some([2.0, 2.0, 2.0, 0.0, 3.0, 1.0]);
            d.rolling_resistance = 0.0;
        });
        let mut world = crate::collision::CollisionWorld::default();
        if vehicle_ahead {
            v.dynamic_boxes.push(obstacle);
        } else {
            world.add(obstacle);
        }
        v.collision = Some(Arc::new(world));
        if on_rails {
            v.set_rail_env(Some(env(None, None)));
        }
        v.set_speed(2.0);
        v.step_physics(0.1);
        v.crashes
    };
    let pole =
        |across: f64, z: f64| crate::collision::Obb::point(DVec3::new(across, 4.15, z), 0.025);
    // a platform 30 cm high, its edge 0.8 m from the track's middle, just ahead of the car
    let platform = crate::collision::Obb::from_box(
        [2.2, 2.9, 0.3, 0.0, 0.0, 0.15],
        DVec3::new(1.9, 5.55, 0.0),
        0.0,
    );
    assert_eq!(
        crashes(true, false, pole(0.9, 1.0)),
        1,
        "a pole beside the track, inside the body"
    );
    assert_eq!(
        crashes(false, false, pole(0.9, 1.0)),
        1,
        "the same pole and a bus"
    );
    assert_eq!(
        crashes(true, false, platform),
        0,
        "a platform's edge under the body"
    );
    assert_eq!(
        crashes(false, false, platform),
        1,
        "the same platform and a bus"
    );
    assert_eq!(
        crashes(true, false, pole(0.0, 1.0)),
        1,
        "a buffer stop on the track"
    );
    assert_eq!(
        crashes(true, false, pole(0.0, 0.1)),
        1,
        "something low on the track"
    );
    assert_eq!(
        crashes(true, true, pole(0.0, 1.0)),
        1,
        "another vehicle on the track"
    );
    assert_eq!(
        crashes(true, true, pole(0.9, 1.0)),
        1,
        "another vehicle at the body's side"
    );
}

/// In a bend each car meets scenery where it stands: a pole beside the second car's body,
/// which the leading car's box does not reach, is in the way, and a platform's edge under
/// that car is not.
#[test]
fn in_a_bend_each_car_meets_what_stands_beside_its_own_body() {
    let bb = [2.4, 10.0, 3.0, 0.0, 0.0, 1.5];
    let ty = {
        let mut ty = (*coupling_test_type(Some(1.0))).clone();
        ty.def.bounding_box = Some(bb);
        Arc::new(ty)
    };
    let mut v = VehicleInstance::new(ty.clone(), VehicleHost::new(Default::default()));
    v.attach_trailer_ex(ty, false);
    v.set_rail_env(Some(env(None, None)));
    // the second car 20° round the bend behind the first's rear coupling
    let h = 340.0f64;
    let (fwd, right) = {
        let r = h.to_radians();
        (
            DVec3::new(r.sin(), r.cos(), 0.0),
            DVec3::new(r.cos(), -r.sin(), 0.0),
        )
    };
    let middle = DVec3::new(0.0, -5.0, 0.0) - fwd * 5.0;
    (v.trailers[0].position, v.trailers[0].heading) = (middle, h);
    let boxes = v
        .scenery_boxes(Some(bb), (v.position, v.body_heading()), DVec3::ZERO)
        .collect::<Vec<_>>();
    let lead = crate::collision::Obb::from_box(bb, v.position, v.body_heading());
    let beside = middle + right * 1.0;
    let pole = crate::collision::Obb::point(beside + DVec3::Z * 1.5, 0.025);
    assert!(
        !pole.overlaps(&lead),
        "the leading car's box does not reach it"
    );
    assert!(
        boxes.iter().any(|b| pole.overlaps(b)),
        "the second car's body does"
    );
    let platform = crate::collision::Obb::point(beside + DVec3::Z * 0.15, 0.15);
    assert!(
        !boxes.iter().any(|b| platform.overlaps(b)),
        "a platform's edge under the second car's body"
    );
}

/// The strip under the body lies on the track's middle, whatever way the car's box is set off
/// to the side: a box 0.8 m to the right still meets something low on the track, and not a
/// platform's edge 0.8 m to the right of the track under it.
#[test]
fn the_strip_lies_on_the_track_though_the_box_is_set_off_to_the_side() {
    let crashes = |obstacle: crate::collision::Obb| {
        let mut v = vehicle(|d| {
            d.bounding_box = Some([2.0, 2.0, 2.0, 0.8, 3.0, 1.0]);
            d.rolling_resistance = 0.0;
        });
        let mut world = crate::collision::CollisionWorld::default();
        world.add(obstacle);
        v.collision = Some(Arc::new(world));
        v.set_rail_env(Some(env(None, None)));
        v.set_speed(2.0);
        v.step_physics(0.1);
        v.crashes
    };
    let low = crate::collision::Obb::point(DVec3::new(0.0, 4.15, 0.1), 0.025);
    let platform = crate::collision::Obb::from_box(
        [2.2, 2.9, 0.3, 0.0, 0.0, 0.15],
        DVec3::new(1.9, 5.55, 0.0),
        0.0,
    );
    assert_eq!(crashes(low), 1, "something low on the track");
    assert_eq!(crashes(platform), 0, "a platform's edge beside it");
}

/// A coupled car with a box meets scenery though the leading car has none: something low on
/// the track, in front of the second car where the leading car stands, stops the train.
#[test]
fn a_coupled_car_meets_scenery_though_the_leading_car_has_no_box() {
    let bb = [2.4, 10.0, 3.0, 0.0, 0.0, 1.5];
    let ty = |bb: Option<[f32; 6]>| {
        let mut ty = (*coupling_test_type(Some(1.0))).clone();
        ty.def.bounding_box = bb;
        ty.def.rolling_resistance = 0.0;
        Arc::new(ty)
    };
    let mut v = VehicleInstance::new(ty(None), VehicleHost::new(Default::default()));
    v.attach_trailer_ex(ty(Some(bb)), false);
    v.set_rail_env(Some(env(None, None)));
    // the second car straight behind the first's rear coupling, its front at y = -5
    (v.trailers[0].position, v.trailers[0].heading) = (DVec3::new(0.0, -10.0, 0.0), 0.0);
    let mut world = crate::collision::CollisionWorld::default();
    world.add(crate::collision::Obb::point(
        DVec3::new(0.0, -4.9, 0.1),
        0.025,
    ));
    v.collision = Some(Arc::new(world));
    v.set_speed(2.0);
    v.step_physics(0.1);
    assert_eq!(v.crashes, 1);
}

/// A car that drives into the side of a standing tram hits it: against other vehicles a rail
/// vehicle keeps its whole width, not only the strip over the track.
#[test]
fn a_car_into_the_side_of_a_tram_hits_it() {
    let mut v = vehicle(|d| d.bounding_box = Some([2.4, 10.0, 3.0, 0.0, 0.0, 1.5]));
    v.set_rail_env(Some(env(None, None)));
    v.collision = Some(Arc::new(crate::collision::CollisionWorld::default()));
    let car = crate::collision::Obb::from_box(
        [1.8, 4.0, 1.5, 0.0, 0.0, 0.75],
        DVec3::new(3.1, 1.0, 0.0),
        90.0,
    )
    .moving(glam::DVec2::new(-4.0, 0.0), 1200.0, 1);
    v.dynamic_boxes.push(car);
    v.step_physics(0.1);
    assert_eq!(
        v.crashes, 1,
        "its nose 1.1 m from the middle: outside the 0.7 m strip, inside the body"
    );
}

#[test]
fn a_map_without_a_line_takes_the_current_for_granted() {
    let mut v = vehicle(|d| d.rail_power = PowerKind::Catenary);
    v.set_rail_env(Some(env(None, None)));
    assert!(v.rail_powered());
    assert_eq!(v.rail_supply(), None);
}

#[test]
fn a_catenary_vehicle_needs_the_wire_to_be_live_under_it() {
    let mut v = vehicle(|d| d.rail_power = PowerKind::Catenary);
    v.set_rail_env(Some(env(Some(LIVE), Some(DEAD))));
    assert!(v.rail_powered(), "the third rail does not matter to it");
    v.set_rail_env(Some(env(Some(DEAD), Some(LIVE))));
    assert!(
        !v.rail_powered(),
        "a dead section stops it, a live third rail does not help"
    );
}

#[test]
fn a_third_rail_vehicle_follows_the_rail() {
    let mut v = vehicle(|d| d.contact_shoes.push([1.0, 0.0, 0.0, 0.0, 0.0, 0.0]));
    assert_eq!(
        v.rail_power_kind(),
        PowerKind::ThirdRail,
        "a contact shoe says so"
    );
    v.set_rail_env(Some(env(Some(DEAD), Some(LIVE))));
    assert!(v.rail_powered());
    v.set_rail_env(Some(env(Some(LIVE), Some(DEAD))));
    assert!(!v.rail_powered());
}

#[test]
fn an_onboard_power_vehicle_needs_no_line() {
    let mut v = vehicle(|d| d.rail_power = PowerKind::OnBoard);
    v.set_rail_env(Some(env(Some(DEAD), Some(DEAD))));
    assert!(v.rail_powered());
}

#[test]
fn a_vehicle_that_says_nothing_is_as_it_was() {
    let mut v = vehicle(|_| {});
    assert_eq!(v.rail_power_kind(), PowerKind::OnBoard);
    v.set_rail_env(Some(env(Some(DEAD), Some(DEAD))));
    assert!(v.rail_powered());
}

#[test]
fn a_rail_wheel_turns_once_with_the_rails() {
    let mut v = vehicle(|d| d.kind = omsi_vehicle::VehicleKind::Other(2));
    v.set_rail_env(Some(env(None, None)));
    v.physics.speed = 10.0;
    let before: Vec<(f32, f32)> = v
        .physics
        .wheels
        .iter()
        .flatten()
        .map(|w| (w.turned, w.radius))
        .collect();
    assert!(!before.is_empty());
    v.step_physics(0.1);
    for (w, (t, _)) in v.physics.wheels.iter().flatten().zip(&before) {
        let expected = v.physics.speed / w.radius.max(0.05) * 0.1;
        assert!(
            (w.turned - t - expected).abs() < 1e-3,
            "turned {} expected {expected}",
            w.turned - t
        );
    }
}

/// A train its scripts drive pulls and brakes as in Omsi.exe: `M_Wheel` over the first axle's
/// wheel even where no axle is marked as driven (the stock A3), less the brakes and
/// `[rollwiderstand]`, over the mass - uphill and in a bend as on the straight.
#[test]
fn a_scripted_train_drives_as_in_omsi_uphill_and_in_a_bend() {
    let speed = |v0: f32, m_wheel: f32, brake: f32| {
        let mut v = vehicle(|d| {
            d.kind = omsi_vehicle::VehicleKind::Other(2);
            d.mass = 20.0;
            d.rolling_resistance = 1500.0;
            for a in &mut d.axles {
                a.wheel_diameter = 0.5;
                a.driven = false;
            }
        });
        let mut hill = env(None, None);
        hill.grade = 0.06;
        hill.radius = 25.0;
        v.set_rail_env(Some(hill));
        v.rail_override_simple(0.1, v0, m_wheel, &[brake; 4]);
        v.physics.speed
    };
    let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-4, "{a} instead of {b}");
    near(
        speed(0.0, 7000.0, 0.0),
        (28_000.0 - 1500.0) / 20_000.0 * 0.1,
    );
    near(
        speed(0.0, -7000.0, 0.0),
        -(28_000.0 - 1500.0) / 20_000.0 * 0.1,
    );
    near(speed(10.0, 0.0, 10_000.0), 10.0 - 41_500.0 / 20_000.0 * 0.1);
    near(speed(0.1, 0.0, 10_000.0), 0.0);
    near(speed(0.0, 7000.0, 10_000.0), 0.0);
}

/// Under a contact wire laid as a flat spline at wire height (Poznan Tram, Golczewo) the
/// highest surface is the wire: a vehicle on rails keeps the height and the tilt the track
/// gave it, so its scripts measure the wire from where it really is (#4559). Off the rails
/// the same ground still lifts the body, as before.
#[test]
fn on_the_rails_the_body_is_not_set_down_on_a_wire_overhead() {
    let step = |on_rails: bool| {
        let mut v = vehicle(|d| d.kind = omsi_vehicle::VehicleKind::Other(2));
        // the wire's plate over the right-hand wheels, 5 m up
        v.ground = Some(Arc::new(|x: f64, _y: f64| {
            Some(if x > 0.0 { 5.0 } else { 0.1 })
        }));
        if on_rails {
            v.set_rail_env(Some(env(None, None)));
        }
        v.position = DVec3::new(0.0, 0.0, 0.15);
        (v.pitch, v.bank) = (0.4, 0.0);
        v.step_physics(0.1);
        (v.position.z, v.pitch, v.bank)
    };
    assert_eq!(step(true), (0.15, 0.4, 0.0));
    let (z, _, bank) = step(false);
    assert!(
        z > 2.0 && bank.abs() > 1.0,
        "off the rails: z {z}, bank {bank}"
    );
}

/// Off the rails a vehicle meets scenery with its one whole box, as on `main`, its trailers
/// (an articulated bus's sections) included in it as before; on the rails each car with a box
/// gives the strip over the track and the part above a platform.
#[test]
fn a_road_vehicle_meets_scenery_with_its_one_box() {
    let bb = [2.4, 10.0, 3.0, 0.0, 0.0, 1.5];
    let ty = {
        let mut ty = (*coupling_test_type(Some(1.0))).clone();
        ty.def.bounding_box = Some(bb);
        Arc::new(ty)
    };
    let mut v = VehicleInstance::new(ty.clone(), VehicleHost::new(Default::default()));
    v.attach_trailer_ex(ty, false);
    let at = (v.position, v.body_heading());
    let road: Vec<_> = v.scenery_boxes(Some(bb), at, DVec3::ZERO).collect();
    let whole = crate::collision::Obb::from_box(bb, at.0, at.1);
    assert!(
        matches!(road.as_slice(), [b] if b.center == whole.center && b.half == whole.half
            && (b.z0, b.z1) == (whole.z0, whole.z1)),
        "{road:?}"
    );
    assert_eq!(v.scenery_boxes(None, at, DVec3::ZERO).count(), 0);
    v.set_rail_env(Some(env(None, None)));
    assert_eq!(v.scenery_boxes(Some(bb), at, DVec3::ZERO).count(), 4);
    assert_eq!(v.scenery_boxes(None, at, DVec3::ZERO).count(), 2);
}
