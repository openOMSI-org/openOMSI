use super::*;
use crate::collision::CollisionWorld;
use crate::vehicle::tests::coupling_test_type;

const BOX: [f32; 6] = [2.5, 9.0, 3.0, 0.0, 0.0, 1.5];

fn section(mass: f32, axles: &[f32]) -> Arc<VehicleType> {
    let mut ty = (*coupling_test_type(None)).clone();
    ty.def.bounding_box = Some(BOX);
    ty.def.mass = mass;
    ty.def.moment_of_inertia = [300.0, 80.0, 300.0];
    ty.def.cog_height = 1.2;
    ty.def.axles = axles
        .iter()
        .map(|&long| omsi_vehicle::Axle {
            long,
            max_width: 2.4,
            min_width: 1.76,
            wheel_diameter: 0.94,
            spring: 260.0,
            max_force: 100.0,
            damper: 20.0,
            ..Default::default()
        })
        .collect();
    ty.model.meshes = vec![omsi_model::MeshDef {
        file: "body.o3d".into(),
        ..Default::default()
    }];
    ty.meshes = vec![VehicleMesh {
        def_index: 0,
        data: MeshData::default(),
        file: PathBuf::from("body.o3d"),
        stamp: 0,
        materials: Vec::new(),
        overrides: Vec::new(),
        pivot: Mat4::IDENTITY,
        viewpoint: 0,
        skin: Vec::new(),
        keep_winding: false,
    }];
    ty.mesh_bounds = vec![(Vec3::ZERO, 0.0)];
    ty.mesh_boxes = vec![(Vec3::new(-1.25, -4.5, 0.3), Vec3::new(1.25, 4.5, 3.0))];
    Arc::new(ty)
}

/// An articulated bus on level ground, heading north at `speed`: its front section's origin
/// is at zero, its rear section's 10 m behind.
fn bus(speed: f32) -> VehicleInstance {
    bus_of(speed, true)
}

/// [`bus`], its rear section a body of its own or one that follows, as with two joints.
fn bus_of(speed: f32, own_body: bool) -> VehicleInstance {
    let mut v = VehicleInstance::new(
        section(11.0, &[3.2, -2.6]),
        VehicleHost::new(Default::default()),
    );
    v.contact = Some(Arc::new(|_x, _y, _top| crate::rigid::GroundProbe {
        below: Some(0.0),
        above: None,
    }));
    v.rear_section_body = own_body;
    v.attach_trailer(section(7.2, &[-1.0]));
    v.enable_rigid_body();
    for _ in 0..5 {
        v.update(DT);
    }
    assert_eq!(v.trailers[0].body.is_some(), own_body);
    v.set_speed(speed);
    v
}

const DT: f32 = 1.0 / 60.0;

fn wall(half: [f64; 2], x: f64, y: f64, heading: f64) -> Obb {
    let size = [
        2.0 * half[0] as f32,
        2.0 * half[1] as f32,
        4.0,
        0.0,
        0.0,
        2.0,
    ];
    Obb {
        id: 5,
        ..Obb::from_box(size, DVec3::new(x, y, 0.0), heading)
    }
}

fn into_wall(v: &mut VehicleInstance, wall: Obb) {
    let mut world = CollisionWorld::default();
    world.add(wall);
    v.collision = Some(Arc::new(world));
}

fn rear_box(v: &VehicleInstance) -> Obb {
    Obb::from_box(BOX, v.trailers[0].position, v.trailers[0].body_heading())
}

fn parts_marked(v: &mut VehicleInstance) -> Vec<usize> {
    let mut parts: Vec<_> = std::iter::from_fn(|| v.next_body_mark())
        .map(|(part, _)| part)
        .collect();
    parts.dedup();
    parts
}

#[test]
fn reversing_into_a_wall_the_rear_section_stops_the_bus_and_is_dented() {
    let mut v = bus(-3.0);
    let wall = wall([10.0, 0.5], 0.0, -16.0, 0.0);
    into_wall(&mut v, wall);
    for _ in 0..90 {
        v.update(DT);
        let c = rear_box(&v).contact(&wall);
        assert!(c.is_none_or(|c| c.depth < 0.06), "{c:?}");
    }
    assert!(v.physics.speed > -0.1, "{}", v.physics.speed);
    assert_eq!(v.crashes, 1);
    assert!(v.last_impact > 20_000.0, "{}", v.last_impact);
    assert_eq!(parts_marked(&mut v), [1], "only the rear section");
    assert!(v.has_damage());
    v.repair_damage();
    assert!(!v.has_damage());
}

/// A wall only the rear section leans into, near its tail: it is turned out of it about
/// the joint and scratched, while the bus drives on.
#[test]
fn a_wall_beside_the_rear_section_turns_it_and_the_bus_drives_on() {
    let mut v = bus(5.0);
    let wall = wall([0.5, 1.0], 1.65, -12.0, 0.0);
    into_wall(&mut v, wall);
    let (mut touched, mut turned) = (false, 0.0f64);
    for _ in 0..180 {
        v.update(DT);
        touched |= v.trailers[0].damage.any();
        turned = turned.max(((v.trailers[0].heading + 180.0).rem_euclid(360.0) - 180.0).abs());
    }
    assert!(touched && turned > 0.2, "{touched} {turned}");
    assert!(
        v.position.y > 8.0 && v.physics.speed > 2.5,
        "{:?}",
        v.position
    );
    assert!(!parts_marked(&mut v).contains(&0));
}

#[test]
fn a_car_the_rear_section_backs_into_is_handed_the_blow() {
    let mut v = bus(-3.0);
    let car = Obb::from_box(
        [1.8, 4.2, 1.5, 0.0, 0.0, 0.8],
        DVec3::new(0.0, -17.0, 0.0),
        0.0,
    )
    .moving(glam::DVec2::ZERO, 1_200.0, 7);
    let mut hits = Vec::new();
    for _ in 0..30 {
        v.dynamic_boxes = vec![car];
        v.update(DT);
        hits.extend(v.take_dynamic_impacts());
    }
    let first = hits.first().expect("the car was never handed the hit");
    assert_eq!(first.obstacle_id, -9);
    assert!(first.energy > 1000.0 && first.push.y < -0.9, "{first:?}");
    assert!((first.point.y + 14.9).abs() < 0.5, "{first:?}");
}

/// Put down with its rear section inside a depot hall's box, the bus drives out of it.
#[test]
fn a_rear_section_put_down_inside_a_box_is_left_alone() {
    let mut v = bus(0.0);
    into_wall(&mut v, wall([1.0, 1.0], 1.5, -12.0, 0.0));
    v.trailers[0].realign();
    v.update(DT);
    v.set_speed(4.0);
    for _ in 0..60 {
        v.update(DT);
    }
    assert!(v.position.y > 3.0, "{:?}", v.position);
    assert_eq!(v.crashes, 0);
}

/// An AI articulated bus hit in its rear section takes the dent there.
#[test]
fn a_blow_from_outside_lands_on_the_section_it_hits() {
    let mut v = bus(0.0);
    v.receive_dynamic_impact(Vec3::new(1.25, -11.0, 0.8), -Vec3::X, 8.0, 60_000.0);
    assert_eq!(parts_marked(&mut v), [1]);
    v.receive_dynamic_impact(Vec3::new(1.25, 1.0, 0.8), -Vec3::X, 8.0, 60_000.0);
    assert_eq!(parts_marked(&mut v), [0]);
}

/// The tail lamps of an articulated bus are its rear section's.
#[test]
fn a_blow_at_the_tail_puts_out_the_rear_sections_lamp() {
    let mut v = bus(0.0);
    let lamp = |x: f32| omsi_model::LightEnh2 {
        pos: [x, -4.4, 0.9],
        variable: "1".into(),
        factor: 1.0,
        ..Default::default()
    };
    let rear = Arc::make_mut(&mut v.trailers[0].ty);
    rear.model.meshes[0].light_enh_2 = vec![lamp(1.0), lamp(-1.0)];
    v.update(DT);
    assert_eq!(v.trailers[0].light_fade, [1.0, 1.0]);
    v.receive_dynamic_impact(Vec3::new(1.0, -14.5, 0.9), Vec3::Y, 8.0, 150_000.0);
    v.update(DT);
    assert_eq!(v.trailers[0].light_fade, [0.0, 1.0]);
    assert!(v.beam_out(1, Vec3::new(1.0, -4.4, 0.9)));
    assert!(!v.beam_out(1, Vec3::new(-1.0, -4.4, 0.9)));
    v.repair_damage();
    v.update(DT);
    assert_eq!(v.trailers[0].light_fade, [1.0, 1.0]);
}

/// A pusher's scripts see the engine in its rear section, and mend or break that one.
#[test]
fn the_scripts_see_and_set_the_engine_of_the_rear_section() {
    let mut v = VehicleInstance::new(section(11.0, &[3.2]), VehicleHost::new(Default::default()));
    v.model_only_vars.push("damage_engine".into());
    v.set_var("Damage_Engine", 0.0);
    let mut rear = section(7.2, &[-1.0]);
    Arc::get_mut(&mut rear).unwrap().def.damage.engine =
        omsi_vehicle::EnginePlace::At([0.0, -4.0, 0.8]);
    v.attach_trailer(rear);
    let engines = |v: &VehicleInstance| [v.damage.engine, v.trailers[0].damage.engine];
    v.trailers[0].damage.engine = 1.0;
    v.update_damage(DT);
    assert_eq!(v.var("Damage_Engine"), Some(1.0));
    assert_eq!(v.engine_torque_factor(), 0.0);
    v.set_var("Damage_Engine", 0.0);
    v.update_damage(DT);
    assert_eq!(engines(&v), [0.0, 0.0]);
    assert_eq!(v.engine_torque_factor(), 1.0);
    v.set_var("Damage_Engine", 0.5);
    v.update_damage(DT);
    assert_eq!(engines(&v), [0.0, 0.5]);
    v.damage.engine = 0.4;
    v.set_var("Damage_Engine", 0.2);
    v.update_damage(DT);
    assert_eq!(engines(&v), [0.2, 0.2]);
    assert_eq!(v.var("Damage_Engine"), Some(0.2));
}

/// The step's hits on a wall come from one solver, whichever the rear section has: one crash,
/// that destroys no more than the bus brought along, and dents on that section alone.
#[test]
fn either_kind_of_rear_section_meets_a_wall_once() {
    for own_body in [true, false] {
        let mut v = bus_of(-3.0, own_body);
        let wall = wall([10.0, 0.5], 0.0, -16.0, 0.0);
        into_wall(&mut v, wall);
        for _ in 0..90 {
            v.update(DT);
            let c = rear_box(&v).contact(&wall);
            assert!(c.is_none_or(|c| c.depth < 0.06), "own {own_body}: {c:?}");
        }
        assert!(
            v.physics.speed > -0.1,
            "own {own_body}: {}",
            v.physics.speed
        );
        assert_eq!(v.crashes, 1, "own {own_body}");
        let brought = 0.5 * (11_000.0 + 7_200.0) * 3.0f32.powi(2);
        assert!(
            v.last_crash > 0.3 * brought && v.last_crash < 1.05 * brought,
            "own {own_body}: {} J of {brought} J",
            v.last_crash
        );
        assert_eq!(parts_marked(&mut v), [1], "own {own_body}");
        v.repair_damage();
        assert!(!v.has_damage(), "own {own_body}");
    }
}

/// A rear section that follows is still turned out of a wall beside it about its joint.
#[test]
fn a_wall_beside_a_rear_section_that_follows_turns_it() {
    let mut v = bus_of(5.0, false);
    into_wall(&mut v, wall([0.5, 1.0], 1.65, -12.0, 0.0));
    let (mut touched, mut turned) = (false, 0.0f64);
    for _ in 0..180 {
        v.update(DT);
        touched |= v.trailers[0].damage.any();
        turned = turned.max(((v.trailers[0].heading + 180.0).rem_euclid(360.0) - 180.0).abs());
    }
    assert!(touched && turned > 0.2, "{touched} {turned}");
    assert!(v.position.y > 8.0, "{:?}", v.position);
    assert!(!parts_marked(&mut v).contains(&0));
}

/// A car takes the blow of the section that strikes it: the front's own mass, or that of a
/// rear section that is a body of its own; one that follows strikes with the front's.
#[test]
fn a_car_is_struck_with_the_mass_of_the_section_that_hits_it() {
    let struck_with = |speed: f32, own_body: bool| {
        let mut v = bus_of(speed, own_body);
        let ahead = if speed > 0.0 { 7.0 } else { -17.0 };
        let car = Obb::from_box(
            [1.8, 4.2, 1.5, 0.0, 0.0, 0.8],
            DVec3::new(0.0, ahead, 0.0),
            0.0,
        )
        .moving(glam::DVec2::ZERO, 1_200.0, 7);
        for _ in 0..30 {
            v.dynamic_boxes = vec![car];
            v.update(DT);
            if let Some(hit) = v.take_dynamic_impacts().first() {
                return hit.mass;
            }
        }
        panic!("the car was never struck");
    };
    assert_eq!(struck_with(3.0, true), 11_000.0);
    assert_eq!(struck_with(3.0, false), 11_000.0);
    assert_eq!(struck_with(-3.0, true), 7_200.0);
    assert_eq!(struck_with(-3.0, false), 11_000.0);
}

/// A bus with two joints has no section with a body of its own: the last one, backed into a
/// wall, takes the dent and stops the bus.
#[test]
fn a_bus_with_two_joints_backs_into_a_wall_with_its_last_section() {
    let mut v = bus(0.0);
    v.attach_trailer(section(7.2, &[-1.0]));
    for _ in 0..5 {
        v.update(DT);
    }
    assert!(v.trailers.iter().all(|t| t.body.is_none()));
    v.set_speed(-3.0);
    into_wall(&mut v, wall([10.0, 0.5], 0.0, -26.0, 0.0));
    for _ in 0..90 {
        v.update(DT);
    }
    assert!(v.physics.speed > -0.3, "{}", v.physics.speed);
    assert_eq!(v.crashes, 1);
    assert_eq!(parts_marked(&mut v), [2]);
}

/// Pressed against a wall, the rear section goes from a body of its own to one that follows
/// and back (a vehicle coupled on behind by hand and taken off again): the wall is no second
/// crash, and still holds it. (A body started without what the part had known took the wall
/// for a box it was put down in and went through it.)
#[test]
fn a_wall_holds_the_rear_section_through_coupling_and_uncoupling() {
    let mut v = bus(-3.0);
    let wall = wall([10.0, 0.5], 0.0, -16.0, 0.0);
    into_wall(&mut v, wall);
    let run = |v: &mut VehicleInstance, steps: usize, when: &str| {
        for _ in 0..steps {
            v.update(DT);
            let c = rear_box(v).contact(&wall);
            assert!(c.is_none_or(|c| c.depth < 0.06), "{when}: {c:?}");
        }
    };
    run(&mut v, 60, "backed into it");
    assert_eq!(v.crashes, 1);
    // (a short one, that the wall behind leaves alone where it is put)
    v.attach_trailer(section(1.0, &[-1.0]));
    run(&mut v, 30, "coupled");
    assert!(v.trailers[0].body.is_none());
    v.detach_last_trailer();
    run(&mut v, 30, "uncoupled");
    assert!(v.trailers[0].body.is_some());
    assert_eq!(v.crashes, 1, "the same wall counted again");
    v.set_speed(-1.0);
    run(&mut v, 60, "pushed back again");
    assert!(v.physics.speed > -0.1, "{}", v.physics.speed);
}

/// Put down in a bend with its rear section inside a box (a LAN spawn beside a hall), the
/// section follows for a step and is a body from the next: that box is no crash in either,
/// and the bus drives out of it.
#[test]
fn a_box_the_rear_section_is_put_down_in_stays_left_alone_when_its_body_starts() {
    let mut v = bus(0.0);
    into_wall(&mut v, wall([1.0, 1.0], 1.5, -12.0, 0.0));
    let (position, rotation) = (v.position, v.body_rotation());
    let part = &mut v.trailers[0];
    part.realign();
    let behind = DVec3::Y * part.pivot_length() as f64;
    part.place_pivot(part.coupling_point(position, rotation) - behind);
    v.update(DT);
    assert!(v.trailers[0].body.is_none());
    v.update(DT);
    assert!(v.trailers[0].body.is_some());
    v.set_speed(4.0);
    for _ in 0..60 {
        v.update(DT);
    }
    assert!(v.position.y > 3.0, "{:?}", v.position);
    assert_eq!(v.crashes, 0);
}

/// Driven into a wall, the front section stops with the rear one behind it: one crash, that
/// takes what the whole bus brought along when that one is a body of its own, and dents on
/// the front alone.
#[test]
fn a_wall_ahead_stops_both_sections_in_one_crash() {
    let mut v = bus(3.0);
    into_wall(&mut v, wall([10.0, 0.5], 0.0, 7.0, 0.0));
    for _ in 0..90 {
        v.update(DT);
    }
    assert!(v.physics.speed < 0.1, "{}", v.physics.speed);
    assert_eq!(v.crashes, 1);
    let brought = 0.5 * (11_000.0 + 7_200.0) * 3.0f32.powi(2);
    assert!(
        v.last_crash > 0.7 * brought && v.last_crash < 1.05 * brought,
        "{} J of {brought} J",
        v.last_crash
    );
    assert_eq!(parts_marked(&mut v), [0]);
}

fn players_bus(at: [f64; 2], heading: f64, coming: f64) -> Obb {
    let size = [2.5, 12.0, 3.0, 0.0, 0.0, 1.5];
    let body = Obb::from_box(size, DVec3::new(at[0], at[1], 0.0), heading);
    let h = heading.to_radians();
    let velocity = glam::DVec2::new(h.sin(), h.cos()) * coming;
    crate::vehicle::peer_box(body, velocity, 10_000.0, 7)
}

#[test]
fn the_rear_section_alone_runs_into_another_players_bus() {
    for own_body in [true, false] {
        let mut v = bus_of(-3.0, own_body);
        v.peers.boxes = vec![players_bus([0.0, -21.0], 0.0, 0.0)];
        let mut hits = Vec::new();
        for _ in 0..90 {
            v.update(DT);
            hits.extend(v.take_peer_hits());
            let c = rear_box(&v).contact(&v.peers.boxes[0]);
            assert!(c.is_none_or(|c| c.depth < 0.06), "{c:?}");
        }
        let [(7, hit)] = hits[..] else {
            panic!("{hits:?}")
        };
        assert!(hit.push.y < -0.9 && (hit.point.y + 15.0).abs() < 0.3);
        assert_eq!(v.crashes, 1);
        let pair = crate::vehicle::crash_energy(hit.speed, v.physics.mass_kg, 10_000.0);
        assert!((v.last_impact - 0.5 * pair.min(hit.energy)).abs() < 1.0);
        assert_eq!(parts_marked(&mut v), [1]);
    }
}

#[test]
fn a_player_who_runs_into_the_rear_section_tells_of_it() {
    for own_body in [true, false] {
        let mut v = bus_of(0.0, own_body);
        v.peers.boxes = vec![players_bus([7.2, -11.0], 270.0, 8.0)];
        for _ in 0..4 {
            v.update(DT);
        }
        assert!(v.crashes == 0 && v.take_peer_hits().is_empty());
    }
}

#[test]
fn a_players_blow_on_the_rear_section_dents_it_and_turns_it_about_the_joint() {
    for own_body in [true, false] {
        let blow = |point, push| crate::vehicle::Blow {
            point,
            push,
            speed: 8.0,
            before: 0.0,
            mass: 10_000.0,
        };
        let mut v = bus_of(0.0, own_body);
        let side = blow(DVec3::new(1.5, -13.0, 1.0), -DVec3::X);
        v.dented_by(side.point, side.push, side.speed, 60_000.0);
        v.thrown_by(&side);
        assert_eq!(parts_marked(&mut v), [1]);
        let start = v.trailers[0].position;
        for _ in 0..30 {
            v.update(DT);
        }
        let (rear, front) = (v.trailers[0].position.x - start.x, v.position.x);
        assert!(rear < -0.2 && front.abs() < -0.3 * rear, "{rear} {front}");

        let mut v = bus_of(0.0, own_body);
        v.thrown_by(&blow(DVec3::new(0.0, -15.0, 1.0), DVec3::Y));
        v.update(DT);
        assert!((2.0..6.0).contains(&v.physics.speed), "{}", v.physics.speed);

        let mut v = bus_of(0.0, own_body);
        v.thrown_by(&blow(DVec3::new(0.0, 4.5, 1.0), -DVec3::Y));
        v.update(DT);
        assert!(
            (-6.0..-2.0).contains(&v.physics.speed),
            "{}",
            v.physics.speed
        );
        if let Some(rear) = &v.trailers[0].body {
            let apart = rear.forward_speed() - v.physics.speed;
            assert!(apart.abs() < 0.3, "both sections move: {apart}");
        }
    }
}

/// The rear section's right wheel, rolled 3 m with a kerb `kerb` high that starts at `x`.
fn wheel_marks(x: f64, kerb: f64) -> Vec<omsi_geometry::damage::Scuff> {
    const HUB: f32 = 0.45;
    let mut v = bus(3.0);
    let rear = Arc::make_mut(&mut v.trailers[0].ty);
    rear.model.meshes[0].animations = vec![omsi_model::Animation {
        variable: "Wheel_Rotation_2_R".into(),
        ..Default::default()
    }];
    let ring = |x: f32, k: usize| {
        let (sin, cos) = (k as f32 / 16.0 * std::f32::consts::TAU).sin_cos();
        Vec3::new(x, 0.48 * cos, 0.48 * sin)
    };
    rear.meshes[0].data.positions = (0..32)
        .map(|k| ring(if k < 16 { -0.15 } else { 0.15 }, k))
        .collect();
    rear.meshes[0].data.indices = vec![0, 1, 2];
    rear.mesh_boxes = vec![(Vec3::new(-0.15, -0.48, -0.48), Vec3::new(0.15, 0.48, 0.48))];
    v.contact = Some(Arc::new(move |at: f64, _y: f64, _top: f64| {
        crate::rigid::GroundProbe {
            below: Some(if at > x { kerb } else { 0.0 }),
            above: None,
        }
    }));
    v.trailers[0].position.z = 0.0;
    for step in 0..60 {
        let turned = Mat4::from_rotation_x(-0.05 * step as f32 / HUB);
        v.trailers[0].mesh_transforms[0] =
            Mat4::from_translation(Vec3::new(1.05, -1.0, HUB)) * turned;
        v.scuff_wheels(DT);
    }
    let marked = v.trailers[0].damage.any();
    let marks: Vec<_> = std::iter::from_fn(|| v.next_body_mark())
        .map(|(part, mark)| match mark {
            BodyMark::Scuff(s) if part == 1 => s.scuff,
            other => panic!("{part} {other:?}"),
        })
        .collect();
    // (a repair is offered for it)
    assert_eq!(marked, !marks.is_empty());
    marks
}

#[test]
fn a_kerb_marks_the_wheel_that_rolls_along_it() {
    // (the tyre's outer side is at 1.2 m)
    assert!(wheel_marks(1.25, 0.15).is_empty(), "beside the kerb");
    assert!(wheel_marks(0.5, 0.15).is_empty(), "wholly on it");
    assert!(wheel_marks(1.15, 0.03).is_empty(), "a lowered kerb");
    let low = wheel_marks(1.15, 0.08);
    assert!((3..=14).contains(&low.len()), "{}", low.len());
    assert!(
        low.iter().all(|s| !s.rim && s.outward == Vec3::X),
        "{low:?}"
    );
    assert!(wheel_marks(1.15, 0.2).iter().all(|s| s.rim));
}
