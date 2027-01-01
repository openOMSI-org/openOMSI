use super::*;
use crate::SimClock;
use omsi_script::{Host, NameId, Stacks, State};

fn call(host: &mut VehicleHost, name: &str, stacks: &mut Stacks) {
    let mut state = State::default();
    host.callback(name, NameId::default(), stacks, &mut state);
}

#[test]
fn mass_and_difflock_macros_round_trip_and_clamp() {
    let mut host = VehicleHost::new(SimClock::default());
    host.extended.consist_mass_t = vec![12.0, 7.5];
    host.extended.consist_difflock = vec![vec![0.0, 0.25], vec![0.0]];
    let mut s = Stacks::default();

    s.push(0.0);
    call(&mut host, "GetMass", &mut s);
    assert!((s.pop() - 12.0).abs() < 1e-4);

    s.push(1.0);
    s.push(999.0);
    call(&mut host, "SetMass", &mut s);
    s.push(1.0);
    call(&mut host, "GetMass", &mut s);
    assert!((s.pop() - 500.0).abs() < 1e-4);
    assert_eq!(host.extended.mass_writes, vec![(1, 500.0)]);

    s.push(0.0);
    s.push(1.0);
    call(&mut host, "GetDifflock", &mut s);
    assert!((s.pop() - 0.25).abs() < 1e-4);

    s.push(0.0);
    s.push(1.0);
    s.push(1.5);
    call(&mut host, "SetDifflock", &mut s);
    s.push(0.0);
    s.push(1.0);
    call(&mut host, "GetDifflock", &mut s);
    assert!((s.pop() - 1.0).abs() < 1e-4);
    assert_eq!(host.extended.difflock_writes, vec![(0, 1, 1.0)]);

    s.push(5.0);
    s.push(0.0);
    call(&mut host, "GetDifflock", &mut s);
    assert_eq!(s.pop(), 0.0);
}

#[test]
fn droppoint_reports_saved_pose_in_local_bus_coordinates() {
    let mut host = VehicleHost::new(SimClock::default());
    host.extended.consist_poses = vec![(DVec3::new(10.0, 20.0, 0.0), Quat::IDENTITY)];
    let mut s = Stacks::default();

    s.push(0.0);
    s.push(42.0);
    call(&mut host, "SetDroppoint", &mut s);

    host.extended.consist_poses = vec![(
        DVec3::new(10.0, 25.0, 0.0),
        Quat::from_rotation_z(-std::f32::consts::FRAC_PI_2),
    )];
    s.push(0.0);
    s.push(42.0);
    call(&mut host, "GetDroppoint", &mut s);
    assert!((s.reg[0] - 5.0).abs() < 1e-4);
    assert!(s.reg[1].abs() < 1e-4);
    assert!(s.reg[2].abs() < 1e-4);
    assert!((s.reg[5] - std::f32::consts::FRAC_PI_2).abs() < 1e-4);

    s.push(0.0);
    s.push(99.0);
    call(&mut host, "GetDroppoint", &mut s);
    assert_eq!(&s.reg[0..6], &[0.0; 6]);
}

#[test]
fn reflection_and_human_id_macros_validate_indices() {
    let mut host = VehicleHost::new(SimClock::default());
    host.extended.reflections = vec![[1.0, 2.0, 3.0, 10.0, -5.0, 50.0]];
    host.extended.humans_id_on_path_link = vec![0, 17, 23];
    let mut s = Stacks::default();

    s.push(0.0);
    call(&mut host, "GetReflection", &mut s);
    assert_eq!(s.reg[0..7], [0.0, 1.0, 2.0, 3.0, 10.0, -5.0, 50.0]);

    s.push(0.0);
    s.push(1.5);
    s.push(2.5);
    s.push(3.5);
    s.push(20.0);
    s.push(5.0);
    s.push(200.0);
    call(&mut host, "SetReflection", &mut s);
    assert_eq!(host.extended.reflection_writes, vec![0]);

    s.push(0.0);
    call(&mut host, "GetReflection", &mut s);
    assert_eq!(s.reg[0..7], [0.0, 1.5, 2.5, 3.5, 20.0, 5.0, 110.0]);

    s.push(4.0);
    call(&mut host, "GetReflection", &mut s);
    assert_eq!(s.reg[0..7], [-1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);

    s.push(1.0);
    call(&mut host, "GetHumanIDOnPathLink", &mut s);
    assert_eq!(s.pop(), 17.0);

    s.push(9.0);
    call(&mut host, "GetHumanIDOnPathLink", &mut s);
    assert_eq!(s.pop(), 0.0);
}

#[test]
fn raycast_envir_and_ai_detect_ground_scenery_and_vehicles() {
    let mut host = VehicleHost::new(SimClock::default());
    host.extended.consist_poses = vec![(DVec3::ZERO, Quat::IDENTITY)];
    let mut cw = CollisionWorld::default();
    cw.add(Obb::from_box(
        [2.0, 2.0, 4.0, 0.0, 0.0, 2.0],
        DVec3::new(0.0, 12.0, 0.0),
        0.0,
    ));
    let ground: Arc<dyn Fn(f64, f64) -> Option<f64> + Send + Sync> = Arc::new(|_, _| Some(0.0));
    host.extended.raycast_envir = Some(build_envir_probe(
        host.extended.consist_poses.clone(),
        Some(Arc::new(cw)),
        None,
        Some(ground),
    ));
    host.extended.ai_boxes = vec![Obb::from_box(
        [2.0, 4.0, 2.0, 0.0, 0.0, 1.0],
        DVec3::new(0.0, 20.0, 0.0),
        0.0,
    )];

    let mut s = Stacks::default();
    for v in [0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 30.0] {
        s.push(v);
    }
    call(&mut host, "Raycast_envir", &mut s);
    assert!((s.pop() - 11.0).abs() < 1e-3);

    for v in [0.0, 0.0, 0.0, 2.0, 0.0, 0.0, -1.0, 10.0] {
        s.push(v);
    }
    call(&mut host, "Raycast_envir", &mut s);
    assert!((s.pop() - 2.0).abs() < 0.05);

    for v in [0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 30.0] {
        s.push(v);
    }
    call(&mut host, "Raycast_AI", &mut s);
    assert!((s.pop() - 18.0).abs() < 1e-3);

    for v in [0.0, 0.0, 0.0, 1.0, 0.0, -1.0, 0.0, 30.0] {
        s.push(v);
    }
    call(&mut host, "Raycast_AI", &mut s);
    assert_eq!(s.pop(), -1.0);
}
