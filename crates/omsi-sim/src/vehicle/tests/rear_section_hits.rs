//! What the rear section body runs into takes the blow, as it does from the front: posts
//! break off, cars are pushed, and the scripts are told.

use super::rear_section_body::{
    ARTICULATED_VARIABLES, frame, post_where_the_rear_section_cuts_in, program_of, rear_section,
    tight_front,
};
use super::*;
use crate::collision::Obb;

/// What came of a full-lock bend driven for 14 s past an obstacle inside it.
struct Bend {
    bus: VehicleInstance,
    /// The posts knocked over, in every frame's report.
    fallen: Vec<i64>,
    /// What the cars were handed.
    pushes: Vec<DynamicImpact>,
    /// Where the scripts were told each crash was, and its energy (kJ).
    crashes: Vec<([f32; 3], f32)>,
}

/// The pusher driven into a full-lock bend with `obstacle` where only its rear section passes.
fn drive_the_bend(rear: VehicleType, realistic: bool, obstacle: impl Fn(DVec3) -> Obb) -> Bend {
    drive_the_bend_with(tight_front(), rear, realistic, obstacle)
}

fn drive_the_bend_with(
    front: VehicleType,
    rear: VehicleType,
    realistic: bool,
    obstacle: impl Fn(DVec3) -> Obb,
) -> Bend {
    let place = post_where_the_rear_section_cuts_in(rear_section(true), realistic);
    let mut bus = VehicleInstance::new(Arc::new(front), VehicleHost::new(Default::default()));
    bus.contact = Some(Arc::new(|_x, _y, _top| crate::rigid::GroundProbe {
        below: Some(0.0),
        above: None,
    }));
    bus.attach_trailer(Arc::new(rear));
    bus.enable_rigid_body();
    bus.rigid.as_mut().unwrap().realistic = realistic;
    let (mut fallen, mut pushes, mut crashes) = (Vec::new(), Vec::new(), Vec::new());
    for frame_index in 0..(14 * 60) {
        bus.dynamic_boxes = vec![obstacle(place)];
        let before = (bus.crashes, bus.host.coll_energy);
        let (steering, drive) = if frame_index > 60 {
            (1.0, 3000.0)
        } else {
            (0.0, 0.0)
        };
        frame(&mut bus, 0.85, steering, drive, 0.0);
        fallen.extend(bus.knocked_now.drain(..).map(|(id, _)| id));
        pushes.extend(bus.take_dynamic_impacts());
        if bus.crashes > before.0 {
            crashes.push((bus.host.coll_pos, bus.last_impact / 1000.0));
        }
    }
    Bend {
        bus,
        fallen,
        pushes,
        crashes,
    }
}

fn post(at: DVec3) -> Obb {
    Obb {
        center: at.truncate(),
        half: glam::DVec2::splat(0.1),
        heading: 0.0,
        z0: 0.0,
        z1: 3.0,
        velocity: glam::DVec2::ZERO,
        mass: 0.0,
        pole: None,
        id: 42,
    }
}

/// A post that breaks off (`[crashmode_pole]`, 50 kg, 5 kN) falls to the rear section as it
/// does to the front: once, and the bus drives on over it. Its breaking kept from the bus,
/// it stood again in the next frame and held the rear section like a wall.
#[test]
fn a_breakable_post_the_rear_section_runs_into_falls_once_and_the_bus_drives_on() {
    for realistic in [false, true] {
        let breakable = |at| Obb {
            pole: Some((0.05, 5.0)),
            ..post(at)
        };
        let felled = drive_the_bend(rear_section(true), realistic, breakable);
        assert_eq!(felled.fallen, [42], "realistic {realistic}");
        assert_eq!(felled.bus.knocked, [42]);
        assert_eq!(felled.crashes.len(), 1, "{:?}", felled.crashes);
        let far_off = |at: DVec3| Obb {
            center: at.truncate() + glam::DVec2::splat(500.0),
            ..post(at)
        };
        let free = drive_the_bend(rear_section(true), realistic, far_off);
        let (speed, unhindered) = (felled.bus.physics.speed, free.bus.physics.speed);
        assert!(
            speed > 0.95 * unhindered,
            "realistic {realistic}: {speed} m/s after the post, {unhindered} without it"
        );
    }
}

/// A car the rear section swings into is handed the push with the rear section's mass behind
/// it, where it was hit: kept back, it stood there as a wall.
#[test]
fn a_standing_car_the_rear_section_swings_into_is_handed_the_push() {
    for realistic in [false, true] {
        let car = |at| post(at).moving(glam::DVec2::ZERO, 1_000.0, 7);
        let hit = drive_the_bend(rear_section(true), realistic, car);
        let place = post_where_the_rear_section_cuts_in(rear_section(true), realistic);
        assert!(
            !hit.pushes.is_empty(),
            "realistic {realistic}: the car was never handed the push"
        );
        for push in &hit.pushes {
            assert_eq!((push.obstacle_id, push.mass), (-9, 7_200.0), "{push:?}");
            assert!(
                (push.point - place).truncate().length() < 0.5,
                "{push:?} at {place:?}"
            );
        }
    }
}

/// A rear section that shares the front's scripts (`[scriptshare]`) tells those of its crash,
/// at its place behind the front (`coll_pos_*` in the front's frame, the bus taken as
/// straight, as for a part that follows); one with scripts of its own tells those alone, at
/// the place on it. The driver's record counts it either way.
#[test]
fn the_scripts_the_rear_section_runs_on_are_told_of_its_crash_where_it_was_hit() {
    const TOLD: &str = "{trigger:collision}\n(L.L.told) 1 + (S.L.told)\n(L.S.coll_pos_x) (S.L.told_x)\n(L.S.coll_pos_y) (S.L.told_y)\n(L.S.coll_energy) (S.L.told_energy)\n{end}\n{frame}\n{end}\n";
    const TOLD_VARIABLES: &str = "told\ntold_x\ntold_y\ntold_energy\n";
    for shared in [true, false] {
        let mut front = tight_front();
        let names = format!("{ARTICULATED_VARIABLES}{TOLD_VARIABLES}");
        front.program = program_of("told_front", TOLD, &names);
        let mut rear = rear_section(true);
        rear.def.script_share = shared;
        rear.program = program_of("told_rear", TOLD, TOLD_VARIABLES);
        let breakable = |at| Obb {
            pole: Some((0.05, 5.0)),
            ..post(at)
        };
        let hit = drive_the_bend_with(front, rear, false, breakable);
        assert_eq!(hit.bus.crashes, 1);
        assert!(hit.bus.last_crash > 0.0);
        let (point, energy) = if shared {
            let told = |name: &str| hit.bus.var(name).unwrap();
            assert_eq!(told("told"), 1.0, "the front's scripts run the event once");
            (
                [told("told_x"), told("told_y")],
                (told("told_energy"), hit.crashes[0].1),
            )
        } else {
            let own = hit.bus.trailers[0].run.as_deref();
            let own = own.expect("the rear section runs its own scripts");
            let told = |name: &str| own.own(name).unwrap();
            assert_eq!(told("told"), 1.0, "its own scripts run the event once");
            assert_eq!(hit.bus.var("told"), Some(0.0), "the front's do not");
            assert_eq!(hit.bus.host.coll_pos, [0.0; 3]);
            (
                [told("told_x"), told("told_y")],
                (told("told_energy"), hit.crashes[0].1),
            )
        };
        // the post stands inside the bend, at the rear section's right side
        assert!((point[0] - 1.25).abs() < 0.2, "shared {shared}: {point:?}");
        // (its box reaches from 5.1 m ahead of its origin to 1.9 m behind, and that origin
        // stands 10.2 m behind the front's)
        let behind = if shared { 10.2 } else { 0.0 };
        assert!(
            (-1.9..=5.1).contains(&(point[1] + behind)),
            "shared {shared}: {point:?}"
        );
        assert!(
            energy.0 > 0.0 && (energy.0 - energy.1).abs() < 1e-3,
            "{energy:?}"
        );
    }
}
