//! A sliding wheel in the realistic model: its friction against the slide (`tyre::sliding`),
//! the same force on the wheel's turning (`Contact::sliding_pull`), and a bus sliding on
//! locked wheels against references that know nothing of openOMSI's tyres: a single-track
//! model and a body on four Coulomb contacts.

use super::*;

/// The road's grip on ice, as `road_grip` gives a frozen wet road.
const ICE: f32 = 0.12;

/// `bus()` rolling at 40 km/h on the flat with grip `friction` in the realistic model, held
/// at that speed for three seconds with the steering at `steer`: the start of every case.
fn rolling_at_40(friction: f32, steps_per_second: f32, steer: f32) -> RigidBody {
    let flat = road(1e9, 0.0);
    let mut body = RigidBody::from_definition(&bus(), &[]);
    body.realistic = true;
    body.friction = friction;
    body.place(DVec3::ZERO, 0.0);
    run(&mut body, 1.0, 0.0, 0.0, &flat);
    let speed = 40.0 / 3.6;
    body.velocity = body.orientation.mul_vec3(Vec3::Y) * speed;
    for wheel in body.wheels.iter_mut() {
        wheel.spin = speed / wheel.radius;
    }
    let no_brakes = vec![0.0; body.wheels.len()];
    for _ in 0..(3.0 * steps_per_second) as usize {
        let drive = ((speed - body.forward_speed()) * body.mass * 2.0 + 1000.0) * 0.47;
        body.step(1.0 / steps_per_second, drive, &no_brakes, steer, &flat);
    }
    body
}

/// The motion of a body in the plane, in its own frame (x right, y forward): its speed
/// across and along itself (m/s) and its yaw rate (rad/s, to the left).
#[derive(Clone, Copy)]
struct PlaneMotion {
    speed_across: f32,
    speed_along: f32,
    yaw_rate: f32,
}

impl PlaneMotion {
    fn of(body: &RigidBody) -> PlaneMotion {
        let velocity = body.orientation.inverse().mul_vec3(body.velocity);
        PlaneMotion {
            speed_across: velocity.x,
            speed_along: velocity.y,
            yaw_rate: body.omega.z,
        }
    }

    /// The velocity over the road of the point `(across, along)` of the body (m from its
    /// centre of gravity).
    fn at(&self, across: f32, along: f32) -> (f32, f32) {
        (
            self.speed_across - self.yaw_rate * along,
            self.speed_along + self.yaw_rate * across,
        )
    }
}

/// A force in the plane on the body: across and along it (N) and its moment about the
/// vertical through the centre of gravity (N·m, to the left).
type PlaneForce = (f32, f32, f32);

/// Coulomb friction of `limit` newtons at the point `(across, along)` of the body, against
/// that point's velocity over the road.
fn coulomb_at(motion: PlaneMotion, across: f32, along: f32, limit: f32) -> PlaneForce {
    let (slide_across, slide_along) = motion.at(across, along);
    let speed = slide_across.hypot(slide_along);
    if speed < 1e-6 {
        return (0.0, 0.0, 0.0);
    }
    let force_across = -limit * slide_across / speed;
    let force_along = -limit * slide_along / speed;
    (
        force_across,
        force_along,
        across * force_along - along * force_across,
    )
}

/// A body of `mass` and `yaw_inertia` run from `motion` by `forces` until it slows below
/// 0.3 m/s: the heading it has turned at each of `times` (s; deg, counted as
/// `heading_pitch_bank` counts it) and its highest yaw rate (deg/s).
fn reference_run(
    mut motion: PlaneMotion,
    mass: f32,
    yaw_inertia: f32,
    times: &[f32],
    forces: &dyn Fn(PlaneMotion) -> PlaneForce,
) -> (Vec<f32>, f32) {
    let step = 1.0 / 2400.0;
    let (mut elapsed, mut yaw, mut peak_yaw_rate) = (0.0f32, 0.0f32, 0.0f32);
    let mut headings = Vec::new();
    for &until in times {
        while elapsed < until && motion.speed_across.hypot(motion.speed_along) > 0.3 {
            let (force_across, force_along, moment) = forces(motion);
            // (in the body's own frame, which turns at the yaw rate)
            motion.speed_across +=
                (force_across / mass + motion.yaw_rate * motion.speed_along) * step;
            motion.speed_along +=
                (force_along / mass - motion.yaw_rate * motion.speed_across) * step;
            motion.yaw_rate += moment / yaw_inertia * step;
            yaw += motion.yaw_rate * step;
            peak_yaw_rate = peak_yaw_rate.max(motion.yaw_rate.abs());
            elapsed += step;
        }
        headings.push(-yaw.to_degrees());
    }
    (headings, peak_yaw_rate.to_degrees())
}

/// openOMSI's body run on with `brakes` and `steer`, `steps_per_second` steps a second: the
/// heading it has turned at each of `times` (deg), its highest yaw rate (deg/s) and the path
/// it travelled (m).
fn measured_run(
    body: &mut RigidBody,
    brakes: &[f32],
    steer: f32,
    steps_per_second: f32,
    times: &[f32],
) -> (Vec<f32>, f32, f32) {
    let flat = road(1e9, 0.0);
    let (start_heading, _, _) = body.heading_pitch_bank();
    let (mut elapsed, mut peak_yaw_rate, mut path) = (0.0f32, 0.0f32, 0.0f32);
    let mut headings = Vec::new();
    for &until in times {
        while elapsed < until - 1e-4 && body.velocity.length() > 0.3 {
            body.step(1.0 / steps_per_second, 0.0, brakes, steer, &flat);
            elapsed += 1.0 / steps_per_second;
            peak_yaw_rate = peak_yaw_rate.max(body.omega.z.abs());
            path += body.velocity.length() / steps_per_second;
        }
        let (heading, _, _) = body.heading_pitch_bank();
        headings.push((((heading - start_heading + 540.0) % 360.0) - 180.0) as f32);
    }
    (headings, peak_yaw_rate.to_degrees(), path)
}

/// The rear axle braked to lock at 40 km/h on ice (a handbrake pulled while rolling), with
/// the small yaw a real road always gives: openOMSI's body stepped `steps_per_second` times a
/// second, its motion as the brakes come on, and the brakes.
fn locked_rear_on_ice(steps_per_second: f32) -> (RigidBody, PlaneMotion, Vec<f32>) {
    let mut body = rolling_at_40(ICE, steps_per_second, 0.0);
    body.omega.z += 0.02;
    let start = PlaneMotion::of(&body);
    let brakes = body
        .wheels
        .iter()
        .map(|wheel| if wheel.attach.y < 0.0 { 60_000.0 } else { 0.0 })
        .collect();
    (body, start, brakes)
}

/// A bus with its rear axle locked on ice swaps ends - a locked axle has no hold across -
/// and does it as a single-track model with the same mass, axles and yaw inertia does: the
/// front tyres rolling with their cornering stiffness up to mu N, the rear ones rubbing mu N
/// against their slide. Before, a locked wheel sliding sideways rubbed along its tyre and
/// hardly against its slide: the bus spun at 49 °/s against the reference's 28 and had
/// turned 155 degrees after 7 s against 123.
#[test]
fn a_bus_with_its_rear_axle_locked_on_ice_spins_as_a_single_track_model_does() {
    let times = [3.0, 5.0, 7.0];
    let (mut body, start, brakes) = locked_rear_on_ice(60.0);
    let (mass, yaw_inertia) = (body.mass, body.inertia.z);
    let is_front = |wheel: &RigidWheel| wheel.attach.y > 0.0;
    let axle_load = |front: bool| -> f32 {
        let wheels = body.wheels.iter().filter(|wheel| is_front(wheel) == front);
        wheels.map(|wheel| wheel.rest_load).sum()
    };
    let axle_ahead = |front: bool| {
        let wheel = body
            .wheels
            .iter()
            .find(|wheel| is_front(wheel) == front)
            .unwrap();
        wheel.attach.y - body.cog.y
    };
    let (front_load, rear_load) = (axle_load(true), axle_load(false));
    let (front_ahead, rear_ahead) = (axle_ahead(true), axle_ahead(false));
    // the front axle's cornering stiffness as the model's own law gives it: two sides,
    // each carrying half the axle's load
    let front_wheel = body.wheels.iter().find(|wheel| is_front(wheel)).unwrap();
    let front_cornering = 2.0 * tyre::side_cornering_stiffness(front_load / 2.0, front_wheel);
    let single_track = |motion: PlaneMotion| {
        let (front_across, front_along) = motion.at(0.0, front_ahead);
        let slip_angle = front_across.atan2(front_along.abs().max(0.1));
        let front_limit = ICE * front_load;
        let front_side = (-front_cornering * slip_angle).clamp(-front_limit, front_limit);
        let (rear_across, rear_along, rear_moment) =
            coulomb_at(motion, 0.0, rear_ahead, ICE * rear_load);
        (
            front_side + rear_across,
            rear_along,
            -front_ahead * front_side + rear_moment,
        )
    };
    let (reference, reference_peak) =
        reference_run(start, mass, yaw_inertia, &times, &single_track);
    let (measured, measured_peak, _) = measured_run(&mut body, &brakes, 0.0, 60.0, &times);
    for ((time, expected), turned) in times.iter().zip(&reference).zip(&measured) {
        assert!(
            (turned - expected).abs() < 0.08 * expected.abs() + 3.0,
            "at {time} s: turned {turned:.1} deg, the single-track model {expected:.1}"
        );
    }
    assert!(
        (measured_peak - reference_peak).abs() < 0.08 * reference_peak,
        "peak yaw {measured_peak:.1} deg/s, the single-track model {reference_peak:.1}"
    );
}

/// A bus that locks every wheel in a bend on ice (its front tyres already past their grip)
/// keeps much of its yaw while its path runs straight on, as a body sliding on four Coulomb
/// contacts (its wheels' places and loads, with and without the load the braking moves
/// forward) does. Before, it stopped turning after four seconds and then yawed the other
/// way, which no body sliding on four tyres does: 8 degrees at the end against 28–33.
#[test]
fn a_bus_that_locks_every_wheel_in_a_bend_slides_as_a_body_on_four_coulomb_contacts_does() {
    let times = [1.0, 2.0, 4.0, 6.0, 8.0];
    let steer = 0.3;
    let mut body = rolling_at_40(ICE, 60.0, steer);
    let start = PlaneMotion::of(&body);
    let (mass, yaw_inertia) = (body.mass, body.inertia.z);
    // each wheel: across and ahead of the centre of gravity (m), its static load (N)
    let contacts: Vec<(f32, f32, f32)> = body
        .wheels
        .iter()
        .map(|wheel| {
            let place = wheel.attach - body.cog;
            (place.x, place.y, wheel.rest_load)
        })
        .collect();
    let ahead = || contacts.iter().map(|contact| contact.1);
    let wheelbase = ahead().fold(f32::MIN, f32::max) - ahead().fold(f32::MAX, f32::min);
    // the deceleration (mu g, every wheel sliding) moves m mu g h / wheelbase of the load
    // from the rear axle to the front: half of it to each wheel
    let shifted = mass * ICE * 9.81 * body.cog.z / wheelbase / 2.0;
    let runs: Vec<(Vec<f32>, f32)> = [0.0, shifted]
        .iter()
        .map(|&shift| {
            let four_contacts = |motion: PlaneMotion| {
                let mut total = (0.0, 0.0, 0.0);
                for &(across, along, load) in &contacts {
                    let wheel_load = load + shift * along.signum();
                    let force = coulomb_at(motion, across, along, ICE * wheel_load);
                    total = (total.0 + force.0, total.1 + force.1, total.2 + force.2);
                }
                total
            };
            reference_run(start, mass, yaw_inertia, &times, &four_contacts)
        })
        .collect();
    let brakes = vec![80_000.0; body.wheels.len()];
    let (measured, measured_peak, _) = measured_run(&mut body, &brakes, steer, 60.0, &times);
    for (index, time) in times.iter().enumerate() {
        let (static_load, shifted_load) = (runs[0].0[index], runs[1].0[index]);
        let (low, high) = (static_load.min(shifted_load), static_load.max(shifted_load));
        let turned = measured[index];
        assert!(
            turned > low - 0.1 * low.abs() - 1.5 && turned < high + 0.1 * high.abs() + 1.5,
            "at {time} s: turned {turned:.1} deg, the four-contact body {low:.1} .. {high:.1}"
        );
    }
    let reference_peak = runs[0].1.max(runs[1].1);
    assert!(
        measured_peak < 1.15 * reference_peak,
        "peak yaw {measured_peak:.1} deg/s, the four-contact body {reference_peak:.1}"
    );
}

/// The locked rear's spin and the path it slides come out alike at 30, 60 and 144 steps a
/// second: the wheel's turning and the body take one force, at any step. (The game steps
/// at a fixed 1/60 s, `tick.rs`; the other rates check the law, not a game case.)
#[test]
fn a_locked_rear_spins_and_slides_alike_at_any_step_rate() {
    let times = [3.0, 5.0, 7.0];
    let spin_at = |steps_per_second: f32| {
        let (mut body, _, brakes) = locked_rear_on_ice(steps_per_second);
        measured_run(&mut body, &brakes, 0.0, steps_per_second, &times)
    };
    let (headings_at_60, peak_at_60, path_at_60) = spin_at(60.0);
    for steps_per_second in [30.0, 144.0] {
        let (headings, peak, path) = spin_at(steps_per_second);
        for ((time, turned), turned_at_60) in times.iter().zip(&headings).zip(&headings_at_60) {
            assert!(
                (turned - turned_at_60).abs() < 0.03 * turned_at_60.abs() + 1.0,
                "{steps_per_second} a second, {time} s: turned {turned:.1} against {turned_at_60:.1} deg"
            );
        }
        assert!(
            (peak - peak_at_60).abs() < 0.03 * peak_at_60,
            "{steps_per_second} steps a second: peak yaw {peak:.1} deg/s against {peak_at_60:.1}"
        );
        assert!(
            (path - path_at_60).abs() < 0.02 * path_at_60,
            "{steps_per_second} steps a second: slid {path:.1} m against {path_at_60:.1}"
        );
    }
}

/// A sliding wheel's friction: never more than mu N, against its slide, and for a slide
/// straight along the tyre mu N along, as it always was.
#[test]
fn a_sliding_wheel_rubs_against_its_slide() {
    use super::super::tyre::sliding;
    let grip = 10_000.0;
    for slide_along in [-12.0f32, -3.0, -0.2, 0.0, 0.05, 2.0, 9.0] {
        for slide_across in [-4.0f32, -0.5, -0.01, 0.0, 0.3, 2.5] {
            let (along, across) = sliding(grip, slide_along, slide_across);
            let case =
                format!("slide {slide_along} along, {slide_across} across: {along} {across}");
            assert!(along.hypot(across) <= grip * 1.0001, "{case}");
            // beyond the eased start the force lies on the slide's line (the force across
            // is to the tyre's right, the slide across to its right too, so it is negated),
            // pointing the way the slide goes for the tread: back against the road's motion
            if slide_along.hypot(slide_across) >= 0.1 {
                let off_the_line = along * -slide_across - across * slide_along;
                assert!(off_the_line.abs() < 1e-3 * grip, "{case}");
                assert!(along * slide_along - across * slide_across >= 0.0, "{case}");
            }
        }
    }
    assert_eq!(sliding(grip, -8.0, 0.0), (-grip, 0.0));
    assert_eq!(sliding(grip, 3.0, 0.0), (grip, 0.0));
    // a locked wheel turned across its path, sliding 5 m/s to the right and 0.5 m/s back
    // over its tread: almost all of mu N to the left
    let (along, across) = sliding(grip, 0.5, 5.0);
    assert!(
        across < -0.99 * grip && along > 0.09 * grip && along < 0.11 * grip,
        "{along} {across}"
    );
}

/// In OMSI 2's model a sliding wheel's turning is what it was, to the bit: the road pulls
/// it with mu N against its slide along, whatever the tyre slides across.
#[test]
fn the_omsi_model_turns_a_sliding_wheel_exactly_as_before() {
    let body = RigidBody::from_definition(&bus(), &[]);
    let step = 1.0 / 240.0;
    let (friction, load) = (0.5, 25_000.0);
    let grip = friction * load;
    for (spin, speed_along, drive, brake) in [
        (20.0f32, 11.0f32, 0.0f32, 30_000.0f32),
        (30.0, 11.0, 9_000.0, 0.0),
        (-5.0, -3.0, 0.0, 4_000.0),
        (2.0, 6.0, 15_000.0, 1_000.0),
    ] {
        let mut wheel = body.wheels[1].clone();
        wheel.slipping = true;
        wheel.locked = false;
        wheel.spin = spin;
        let contact = Contact {
            r: Vec3::ZERO,
            fwd: Vec3::Y,
            right: Vec3::X,
            base: Vec3::ZERO,
            drive,
            brake,
            braked: brake > 0.0,
            grip: load,
            mu: friction,
            v_long: speed_along,
            slide_across: None,
            lateral: true,
            wheel: Some(1),
            lift: 0.0,
        };
        let radius = wheel.radius.max(0.05);
        let slide = spin * radius - speed_along;
        let road_pull = sign(slide) * grip;
        let expected = spin + step * wheel.inertia_inv * (drive - sign(spin) * brake - road_pull);
        // (cases that neither regrip nor lock in this step: the turning alone is compared)
        let regrips = sign(expected * radius - speed_along) * sign(slide) < 0.0;
        let locks = expected != 0.0 && sign(expected) != sign(spin) && brake > 0.0;
        assert!(!regrips && !locks, "{spin} {speed_along} {drive} {brake}");
        wheel.advance_spin(&contact, 0.0, friction, step);
        assert_eq!(
            wheel.spin.to_bits(),
            expected.to_bits(),
            "{spin} {speed_along} {drive} {brake}"
        );
    }
}
