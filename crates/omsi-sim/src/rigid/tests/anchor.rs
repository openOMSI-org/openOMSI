use super::standing::sd200;
use super::*;

/// A plane rising `along` per metre ahead and `across` per metre to the right.
fn plane(along: f64, across: f64) -> impl Fn(f64, f64, f64) -> GroundProbe {
    move |x, y, top| {
        let z = y * along + x * across;
        if z <= top {
            GroundProbe {
                below: Some(z),
                above: None,
            }
        } else {
            GroundProbe {
                below: None,
                above: Some(z),
            }
        }
    }
}

/// A body put down on the ground `g` at y = 50 m with its wheel at `steer` (-1..1), braked
/// with `brake` on every wheel, after 10 s.
fn standing(
    def: &Vehicle,
    realistic: bool,
    g: &dyn Fn(f64, f64, f64) -> GroundProbe,
    steer: f32,
    brake: f32,
) -> RigidBody {
    let mut rb = RigidBody::from_definition(def, &[]);
    rb.realistic = realistic;
    let z = g(0.0, 50.0, 1e9).below.unwrap_or(0.0) + 1.0;
    rb.place(DVec3::new(0.0, 50.0, z), 0.0);
    steps(&mut rb, 10.0, brake, steer, g);
    rb
}

fn steps(
    rb: &mut RigidBody,
    secs: f32,
    brake: f32,
    steer: f32,
    g: &dyn Fn(f64, f64, f64) -> GroundProbe,
) {
    let brakes = vec![brake; rb.wheels.len()];
    for _ in 0..(secs * 60.0) as usize {
        rb.step(1.0 / 60.0, 0.0, &brakes, steer, g);
    }
}

/// How far (m) a body moved over the ground and how much it turned (degrees) since `at`,
/// `heading`.
fn moved(rb: &RigidBody, at: DVec3, heading: f64) -> (f64, f64) {
    (
        (rb.position - at).truncate().length(),
        ((rb.heading_pitch_bank().0 - heading + 540.0).rem_euclid(360.0) - 180.0).abs(),
    )
}

/// A braked bus with its wheels turned stands still on a grade, and with a crossfall as
/// well, in both road models, the test bus and the SD200 alike: the realistic model's tyres
/// stick to the road, OMSI 2's holds the standing body as a whole (`stand`). The holds along
/// and across a tyre took away speed alone, one after the other, and on a turned wheel each
/// left the other a little of it every substep: the bus crept 3 mm a minute at half lock and
/// 7-8 mm at full lock down a 6 % grade (14 mm with a 6 % crossfall as well), turning as it
/// went. Now it gives a few micrometres as its tyres take the load, and then nothing
/// (measured over the second of two minutes).
#[test]
fn a_braked_bus_with_its_wheels_turned_does_not_creep() {
    for realistic in [false, true] {
        for (name, def) in [("test bus", bus()), ("SD200", sd200())] {
            for (case, along, across, steer) in [
                ("full lock, 6 % grade", 0.06, 0.0, 1.0),
                ("half lock, 6 % grade", 0.06, 0.0, 0.5),
                ("full lock, 6 % crossfall", 0.0, 0.06, 1.0),
                ("full lock, 6 % grade and crossfall", 0.06, 0.06, -1.0),
            ] {
                let g = plane(along, across);
                let mut rb = standing(&def, realistic, &g, steer, 20_000.0);
                steps(&mut rb, 60.0, 20_000.0, steer, &g);
                let (at, heading) = (rb.position, rb.heading_pitch_bank().0);
                steps(&mut rb, 60.0, 20_000.0, steer, &g);
                let (crept, turned) = moved(&rb, at, heading);
                assert!(
                    crept < 1e-6 && turned < 1e-5,
                    "realistic {realistic}, {name}, {case}: crept {crept} m, turned {turned}° \
                     in a minute"
                );
            }
        }
    }
}

/// A braked bus stands still on a crossfall with its wheels straight: it crept 1-3 mm an
/// hour sideways down it before it was held. Over the second of ten minutes.
#[test]
fn a_braked_bus_on_a_crossfall_does_not_creep() {
    for realistic in [false, true] {
        for (name, def) in [("test bus", bus()), ("SD200", sd200())] {
            let g = plane(0.0, 0.06);
            let mut rb = standing(&def, realistic, &g, 0.0, 20_000.0);
            steps(&mut rb, 300.0, 20_000.0, 0.0, &g);
            let (at, heading) = (rb.position, rb.heading_pitch_bank().0);
            steps(&mut rb, 300.0, 20_000.0, 0.0, &g);
            let (crept, turned) = moved(&rb, at, heading);
            assert!(
                crept < 1e-6 && turned < 1e-5,
                "realistic {realistic}, {name}: crept {crept} m, turned {turned}° in 5 min"
            );
        }
    }
}

/// In the realistic model a tyre sticks to the road only while it stands with its brake on:
/// it lets go when the brake is let off (the bus rolls away down the grade), and as it rolls;
/// standing with no brake on, held by its rolling resistance alone, it does not stick at all.
/// In OMSI 2's model no tyre sticks (the body is held as a whole), and the bus rolls away
/// all the same.
#[test]
fn a_tyre_sticks_while_it_stands_braked_and_lets_go_after() {
    for realistic in [false, true] {
        let g = plane(0.06, 0.0);
        let mut rb = standing(&bus(), realistic, &g, 0.0, 20_000.0);
        assert!(
            rb.wheels.iter().all(|w| w.anchor.is_some() == realistic),
            "realistic {realistic}: a braked standing tyre sticks {:?}",
            rb.wheels
                .iter()
                .map(|w| w.anchor.is_some())
                .collect::<Vec<_>>()
        );
        let at = rb.position;
        steps(&mut rb, 0.1, 0.0, 0.0, &g);
        assert!(
            rb.wheels.iter().all(|w| w.anchor.is_none()),
            "realistic {realistic}: a tyre holds on with its brake off"
        );
        steps(&mut rb, 5.0, 0.0, 0.0, &g);
        let rolled = at.y - rb.position.y;
        assert!(
            rolled > 2.0 && rb.wheels.iter().all(|w| w.anchor.is_none()),
            "realistic {realistic}: rolled {rolled} m down the grade with the brake off"
        );
        // on the flat, no brake on
        let flat = plane(0.0, 0.0);
        let rb = standing(&bus(), realistic, &flat, 0.0, 0.0);
        assert!(
            rb.wheels.iter().all(|w| w.anchor.is_none()),
            "realistic {realistic}: an unbraked standing tyre sticks"
        );
    }
}

/// A bus that drives off lets go of the road: the brake off and the drive on, it moves off
/// as it did before its tyres stuck, and none of them holds on.
#[test]
fn a_braked_bus_drives_off_freely() {
    for realistic in [false, true] {
        let g = plane(0.0, 0.0);
        let mut rb = standing(&bus(), realistic, &g, 0.0, 20_000.0);
        let at = rb.position.y;
        let brakes = vec![0.0; rb.wheels.len()];
        for _ in 0..5 * 60 {
            rb.step(1.0 / 60.0, 9000.0, &brakes, 0.0, &g);
        }
        let went = rb.position.y - at;
        // (the same torque from a bus that never stood braked)
        let mut free = standing(&bus(), realistic, &g, 0.0, 0.0);
        let from = free.position.y;
        for _ in 0..5 * 60 {
            free.step(1.0 / 60.0, 9000.0, &brakes, 0.0, &g);
        }
        let free_went = free.position.y - from;
        assert!(
            went > 5.0
                && (went - free_went).abs() < 0.01
                && rb.wheels.iter().all(|w| w.anchor.is_none()),
            "realistic {realistic}: drove {went} m off a braked stand, {free_went} m off a free one"
        );
    }
}

/// A braked bus put somewhere else (a teleport, a reload, a placing) sticks where it is put
/// and is not pulled back to where it stood.
#[test]
fn a_braked_bus_put_elsewhere_sticks_where_it_is_put() {
    for realistic in [false, true] {
        let g = plane(0.06, 0.0);
        let mut rb = standing(&bus(), realistic, &g, 1.0, 20_000.0);
        rb.place(DVec3::new(10.0, 80.0, 80.0 * 0.06 + 1.0), 90.0);
        assert!(
            rb.wheels.iter().all(|w| w.anchor.is_none()),
            "realistic {realistic}: a tyre holds on to the old point"
        );
        steps(&mut rb, 70.0, 20_000.0, 1.0, &g);
        let (at, heading) = (rb.position, rb.heading_pitch_bank().0);
        steps(&mut rb, 60.0, 20_000.0, 1.0, &g);
        let (crept, turned) = moved(&rb, at, heading);
        assert!(
            (rb.position.x - 10.0).abs() < 0.1 && (rb.position.y - 80.0).abs() < 0.1,
            "realistic {realistic}: put at (10, 80), stands at {:?}",
            rb.position
        );
        assert!(
            crept < 1e-6 && turned < 1e-5,
            "realistic {realistic}: crept {crept} m, turned {turned}° where it was put"
        );
    }
}

/// A brake too weak for the grade lets the bus slide (the realistic model's tyres' points of
/// the road going with them); with the brake on hard again it stands where it is then, not
/// pulled back up to where it first stood.
#[test]
fn a_braked_bus_slides_where_its_brakes_do_not_hold_and_stands_where_it_stops() {
    for realistic in [false, true] {
        let g = plane(0.12, 0.0);
        // m g sin a over 4 wheels for a grade of 12 %
        let need = bus().mass * 1000.0 * 9.81 * 0.12 / 4.0;
        let mut rb = standing(&bus(), realistic, &g, 0.0, 2.0 * need);
        let top = rb.position.y;
        steps(&mut rb, 5.0, 0.8 * need, 0.0, &g);
        let slid = top - rb.position.y;
        assert!(
            slid > 1.0,
            "realistic {realistic}: slid {slid} m with 80 % of the brake it needs"
        );
        steps(&mut rb, 3.0, 2.0 * need, 0.0, &g);
        let stopped = rb.position;
        steps(&mut rb, 30.0, 2.0 * need, 0.0, &g);
        let (crept, _) = moved(&rb, stopped, 0.0);
        assert!(
            rb.wheels.iter().all(|w| w.anchor.is_some() == realistic) && crept < 0.001,
            "realistic {realistic}: moved {crept} m after it stopped {slid} m down"
        );
    }
}

/// An articulated bus's rear section holds through its joint, which never sticks to the road:
/// a bus braked on its own wheels with a heavy rear section hung on it does not creep with its
/// wheels turned; its own tyres stick (in the realistic model; OMSI 2's holds the body as a
/// whole), the joint holds what the rear section's brakes bear.
#[test]
fn a_coupled_part_holds_through_its_joint() {
    for realistic in [false, true] {
        let mut rb = RigidBody::from_definition(&bus(), &[]);
        rb.realistic = realistic;
        rb.coupled = vec![CoupledPart {
            point: Vec3::new(0.0, -4.456, 0.503),
            dir: Vec3::Y,
            mass: 8000.0,
            driven_wheels: 0,
            radius: 0.47,
            driven_load: 0.0,
            brake: 20_000.0,
            rolling: 0.0,
            load: 78_000.0,
            joint_load: 0.0,
            lever: 0.0,
            spin: 0.0,
            slipping: false,
            inertia_inv: DEFAULT_INERTIA_INV,
            side: Vec3::ZERO,
        }];
        let g = plane(0.06, 0.0);
        rb.place(DVec3::new(0.0, 50.0, 4.0), 0.0);
        steps(&mut rb, 70.0, 20_000.0, 1.0, &g);
        assert!(
            rb.wheels.iter().all(|w| w.anchor.is_some() == realistic),
            "realistic {realistic}: the body's own braked tyres stick {:?}",
            rb.wheels
                .iter()
                .map(|w| w.anchor.is_some())
                .collect::<Vec<_>>()
        );
        let (at, heading) = (rb.position, rb.heading_pitch_bank().0);
        steps(&mut rb, 60.0, 20_000.0, 1.0, &g);
        let (crept, turned) = moved(&rb, at, heading);
        assert!(
            crept < 1e-6 && turned < 1e-5,
            "realistic {realistic}: crept {crept} m, turned {turned}° in a minute"
        );
    }
}

/// An articulated bus held by its rear section's brakes alone (a pusher's parking brake on its
/// driven rear axle), its front wheels turned and free: in OMSI 2's model it stands still as a
/// whole, as Omsi.exe holds it, and the push of the rear section's weight down the grade counts
/// against those brakes. It crept down a 6 % grade when the rear section's brake did not count
/// as one.
#[test]
fn a_bus_held_by_its_rear_sections_brakes_stands_still() {
    let mut rb = RigidBody::from_definition(&bus(), &[]);
    rb.coupled = vec![CoupledPart {
        point: Vec3::new(0.0, -4.456, 0.503),
        dir: Vec3::Y,
        mass: 8000.0,
        driven_wheels: 2,
        radius: 0.47,
        driven_load: 78_000.0,
        brake: 40_000.0,
        rolling: 500.0,
        load: 78_000.0,
        joint_load: 0.0,
        lever: 0.0,
        spin: 0.0,
        slipping: false,
        inertia_inv: DEFAULT_INERTIA_INV,
        side: Vec3::ZERO,
    }];
    let g = plane(0.06, 0.0);
    rb.place(DVec3::new(0.0, 50.0, 4.0), 0.0);
    steps(&mut rb, 70.0, 0.0, 1.0, &g);
    let (at, heading) = (rb.position, rb.heading_pitch_bank().0);
    steps(&mut rb, 60.0, 0.0, 1.0, &g);
    let (crept, turned) = moved(&rb, at, heading);
    assert!(
        crept < 1e-5 && turned < 1e-5,
        "crept {crept} m, turned {turned}° in a minute"
    );
}

/// A braked bus slides where the road's grip does not hold it, its wheels straight or turned
/// (the realistic model's tyres hold no more than the grip along and across together, OMSI 2's
/// holds the body no further than its tyres grip): on ice (a grip of 0.06) down an 8 % grade,
/// and stands on a grip of 0.10. (On a crossfall the ground pushes no tyre sideways in this
/// model: its push follows the slope along the tyre alone.)
#[test]
fn a_braked_bus_slides_where_the_grip_does_not_hold_it() {
    for realistic in [false, true] {
        for steer in [0.0, 0.5, 1.0] {
            let g = plane(0.08, 0.0);
            let mut slid = [0.0; 2];
            for (n, mu) in [0.06, 0.10].into_iter().enumerate() {
                let mut rb = RigidBody::from_definition(&bus(), &[]);
                rb.realistic = realistic;
                rb.friction = mu;
                rb.place(DVec3::new(0.0, 50.0, 50.0 * 0.08 + 1.0), 0.0);
                steps(&mut rb, 10.0, 20_000.0, steer, &g);
                let at = rb.position;
                steps(&mut rb, 10.0, 20_000.0, steer, &g);
                slid[n] = (rb.position - at).truncate().length();
            }
            assert!(
                slid[0] > 1.0 && slid[1] < 1e-3,
                "realistic {realistic}, steer {steer}: slid {} m on a grip of 0.06, {} m on 0.10 in 10 s",
                slid[0],
                slid[1]
            );
        }
    }
}

/// OMSI 2's model gives nothing when the load moves between the tyres: a bus braked on all
/// its wheels on a 6 % grade, then on its rear axle alone (the parking brake), stands where it
/// stood (Omsi.exe holds a standing body rigidly). The realistic model's tyres give as their
/// springs, a few millimetres (3.2 mm for the test bus, 0.5 mm for the SD200).
#[test]
fn a_bus_gives_as_its_tyres_when_its_brakes_change() {
    for realistic in [false, true] {
        for (name, def) in [("test bus", bus()), ("SD200", sd200())] {
            let g = plane(0.06, 0.0);
            let mut rb = standing(&def, realistic, &g, 0.0, 20_000.0);
            let at = rb.position;
            let rear = rear_brakes(&rb);
            for _ in 0..60 * 60 {
                rb.step(1.0 / 60.0, 0.0, &rear, 0.0, &g);
            }
            let (gave, _) = moved(&rb, at, 0.0);
            let most = if realistic { 0.005 } else { 1e-5 };
            assert!(
                gave < most,
                "realistic {realistic}, {name}: gave {gave} m as the brakes changed"
            );
        }
    }
}

/// The brakes on the rear axle alone (the parking brake), the front wheels straight or turned
/// and free: in OMSI 2's model the bus stands still, as Omsi.exe's does. (Holding the ground
/// under it against a turn too small for the body's f32 orientation to make walked an SD200 a
/// millimetre an hour.) The realistic model's free front tyres roll and yaw the bus on its
/// rear tyres' springs, a fraction of a millimetre an hour, which this does not test. Over
/// ten minutes after the first.
#[test]
fn a_bus_braked_on_its_rear_axle_stands_with_its_wheels_turned() {
    for (name, def) in [("test bus", bus()), ("SD200", sd200())] {
        for steer in [0.0, 1.0] {
            let g = plane(0.06, 0.0);
            let mut rb = standing(&def, false, &g, steer, 20_000.0);
            let rear = rear_brakes(&rb);
            for _ in 0..60 * 60 {
                rb.step(1.0 / 60.0, 0.0, &rear, steer, &g);
            }
            let (at, heading) = (rb.position, rb.heading_pitch_bank().0);
            for _ in 0..600 * 60 {
                rb.step(1.0 / 60.0, 0.0, &rear, steer, &g);
            }
            let (crept, turned) = moved(&rb, at, heading);
            assert!(
                crept < 1e-5 && turned < 1e-5,
                "{name}, steer {steer}: crept {crept} m, turned {turned}° in 10 min"
            );
        }
    }
}

/// The brakes of the rear axle alone (the wheels behind the centre of gravity).
fn rear_brakes(rb: &RigidBody) -> Vec<f32> {
    rb.wheels
        .iter()
        .map(|w| if w.attach.y < 0.0 { 20_000.0 } else { 0.0 })
        .collect()
}

/// The road model switched while the bus stands braked (the realistic model, then OMSI 2's,
/// then the realistic again, as the options allow while driving): OMSI 2's model lets go of
/// the tyres' points of the road, and the bus, moved meanwhile, sticks where it then stands -
/// it is not pulled back to where its tyres first stuck.
#[test]
fn a_bus_switched_between_the_road_models_sticks_where_it_stands() {
    let g = plane(0.06, 0.0);
    let mut rb = standing(&bus(), true, &g, 0.0, 20_000.0);
    assert!(rb.wheels.iter().all(|w| w.anchor.is_some()));
    rb.realistic = false;
    steps(&mut rb, 0.1, 20_000.0, 0.0, &g);
    assert!(
        rb.wheels.iter().all(|w| w.anchor.is_none()),
        "a tyre holds on to its point of the road in OMSI 2's model"
    );
    // the brake let off a moment: it rolls down the grade, and stands again
    let first = rb.position;
    steps(&mut rb, 2.0, 0.0, 0.0, &g);
    steps(&mut rb, 5.0, 20_000.0, 0.0, &g);
    let rolled = (rb.position - first).truncate().length();
    assert!(rolled > 0.1, "rolled {rolled} m with the brake off");
    let at = rb.position;
    rb.realistic = true;
    steps(&mut rb, 30.0, 20_000.0, 0.0, &g);
    let (pulled, _) = moved(&rb, at, 0.0);
    assert!(
        rb.wheels.iter().all(|w| w.anchor.is_some()) && pulled < 0.005,
        "moved {pulled} m after the switch back, {rolled} m from where its tyres first stuck"
    );
}

/// OMSI 2's model holds a standing body only while what pushes it stays within what holds
/// it: along within its brakes, across within its tyres' grip, and both together within the
/// grip of all its tyres (the friction circle). Pushed along and across, each within its
/// bound but not both together, it is not held.
#[test]
fn a_standing_body_is_held_within_its_tyres_grip_along_and_across_together() {
    let mut rb = standing(&bus(), false, &plane(0.0, 0.0), 0.0, 20_000.0);
    let rot = rb.orientation;
    let (mu, load) = (0.5, 20_000.0);
    let contacts: Vec<Contact> = (0..rb.wheels.len())
        .map(|i| Contact {
            r: Vec3::ZERO,
            fwd: rot.mul_vec3(Vec3::Y),
            right: rot.mul_vec3(Vec3::X),
            base: Vec3::ZERO,
            drive: 0.0,
            brake: 1e6,
            braked: true,
            grip: load,
            mu,
            v_long: 0.0,
            slide_across: None,
            lateral: true,
            wheel: Some(i),
            lift: 0.0,
        })
        .collect();
    let standing: Vec<usize> = (0..contacts.len()).collect();
    let grip = mu * load * contacts.len() as f32;
    for (along, across, held) in [
        (0.9, 0.0, true),
        (0.0, 0.9, true),
        (0.6, 0.6, true),
        (0.75, 0.75, false),
        (1.1, 0.0, false),
        (0.0, 1.1, false),
    ] {
        let push = rot.mul_vec3(Vec3::new(across, along, 0.0)) * grip;
        assert_eq!(
            rb.stands(&contacts, &standing, push, rot, rb.mass * 240.0),
            held,
            "pushed {along} of the grip along, {across} across"
        );
    }
}

/// A braked body still sliding sideways is not stood: OMSI 2's model holds it as a whole only
/// once nothing moves across either, as Omsi.exe enters its standing state only from the
/// gripping one. Given 1.5 m/s across, wheels straight and brakes on, it is slowed by its
/// tyres' holds across, as on main (0.39 m/s after the first frame), not stopped dead in one
/// substep as it was when it was stood at once, and stands still after.
#[test]
fn a_body_sliding_sideways_is_slowed_by_its_tyres_and_stands_after() {
    let g = plane(0.0, 0.0);
    let mut rb = standing(&bus(), false, &g, 0.0, 20_000.0);
    let right = rb.orientation.mul_vec3(Vec3::X);
    rb.velocity += right * 1.5;
    steps(&mut rb, 1.0 / 60.0, 20_000.0, 0.0, &g);
    let after = rb.velocity.dot(right);
    assert!(
        after > 0.2,
        "{after} m/s across one frame after being pushed at 1.5 m/s"
    );
    // (the body swings on its springs as it stops, 0.66 deg at first, and is still within 10 s)
    steps(&mut rb, 12.0, 20_000.0, 0.0, &g);
    let (at, heading) = (rb.position, rb.heading_pitch_bank().0);
    steps(&mut rb, 2.0, 20_000.0, 0.0, &g);
    let (crept, turned) = moved(&rb, at, heading);
    assert!(
        crept < 1e-5 && turned < 1e-5,
        "crept {crept} m, turned {turned}° after it stopped"
    );
}
