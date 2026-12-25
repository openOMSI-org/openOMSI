use super::*;

/// With a light brake the last 0.15 m/s takes most of a second. Crossing the
/// tyre's static friction threshold must not stop the whole bus in one substep.
#[test]
fn light_braking_rolls_to_rest_in_both_directions() {
    let g = road(1e9, 0.0);
    for direction in [-1.0, 1.0] {
        let mut rb = RigidBody::from_definition(&bus(), &[]);
        rb.realistic = false;
        rb.place(DVec3::ZERO, 0.0);
        run(&mut rb, 3.0, 0.0, 0.0, &g);
        rb.velocity.y = direction * 0.25;
        let start = rb.position.y;
        // 1 kN of braking plus 1 kN rolling resistance on 10.2 t.
        run(&mut rb, 0.75, 0.0, 250.0, &g);
        let speed = rb.forward_speed() * direction;
        assert!(
            (0.09..0.12).contains(&speed),
            "still rolling at {speed} m/s"
        );
        run(&mut rb, 1.25, 0.0, 250.0, &g);
        let distance = (rb.position.y - start) * direction as f64;
        assert!(
            (0.15..0.17).contains(&distance),
            "stopped after {distance} m"
        );
        assert!(rb.stood);
    }
}

/// The NG272's 7.2 t rear section pushes downhill even at walking pace. A light
/// brake on both sections should slow the train through STANDING before it holds.
#[test]
fn a_coupled_bus_rolls_to_rest_and_stays_put_downhill() {
    let g = ramp(-0.02);
    let mut rb = RigidBody::from_definition(&ng272(), &[]);
    rb.realistic = false;
    rb.coupled = vec![ng272_rear(0.0)];
    rb.place(DVec3::ZERO, 0.0);
    run(&mut rb, 5.0, 0.0, 20_000.0, &g);
    run(&mut rb, 2.25, 0.0, 0.0, &g);
    assert!(rb.forward_speed() > STANDING && !rb.stood);

    rb.coupled[0].brake += 2_000.0;
    let brake = 1_000.0;
    run(&mut rb, 0.4, 0.0, brake, &g);
    let speed = rb.forward_speed();
    assert!(
        !rb.stood && (0.05..STANDING).contains(&speed),
        "rolling at {speed} m/s"
    );

    // About 4.5 kN left after gravity on 15.2 t takes off 0.0012 m/s per
    // substep. Counting only the front section would allow nearly twice that.
    for _ in 0..240 {
        let before = rb.forward_speed();
        rb.step(1.0 / 240.0, 0.0, &[brake; 4], 0.0, &g);
        if rb.stood {
            assert!(before.abs() < 0.0016, "held from {before} m/s");
            break;
        }
    }
    assert!(rb.stood, "did not come to rest");

    let stopped = over_the_tyres(&rb);
    run(&mut rb, 30.0, 0.0, brake, &g);
    let creep = (over_the_tyres(&rb) - stopped).truncate().length();
    assert!(rb.stood && creep < 0.001, "crept {creep} m downhill");
}

/// The bank (degrees) of a body standing on the flat, `brake` newtons on every wheel, frame
/// by frame for 3 s after a roll kick of 0.02 rad/s, measured from where it stood before;
/// and how far its centre of gravity has moved sideways 10 s later, the sway over (m).
fn sway_after_a_kick(realistic: bool, brake: f32) -> (Vec<f32>, f64) {
    let mut rb = RigidBody::from_definition(&bus(), &[]);
    rb.realistic = realistic;
    rb.place(DVec3::ZERO, 0.0);
    let g = road(1e9, 0.0);
    run(&mut rb, 4.0, 0.0, brake, &g);
    let (_, _, before) = rb.heading_pitch_bank();
    let x = rb.position.x;
    rb.omega.y += 0.02;
    let brakes = vec![brake; rb.wheels.len()];
    let bank = (0..180)
        .map(|_| {
            rb.step(1.0 / 60.0, 0.0, &brakes, 0.0, &g);
            rb.heading_pitch_bank().2 - before
        })
        .collect();
    run(&mut rb, 10.0, 0.0, brake, &g);
    (bank, rb.position.x - x)
}

/// The largest bank, and how far the body swings past level the other way (both degrees).
fn swing(bank: &[f32]) -> (f32, f32) {
    let peak = bank
        .iter()
        .fold(0.0f32, |m, b| if b.abs() > m.abs() { *b } else { m });
    let past = bank.iter().map(|b| -b * peak.signum()).fold(0.0, f32::max);
    (peak.abs(), past)
}

/// A bus at a stop with its brakes on, its body given a jolt about its length (it kneels and
/// rises, people get on), sways back into level as the same bus does with the brakes off:
/// the same lean, once past level and back. Holding the brakes must not take the roll's own
/// motion away (that left a bus leaning stiffly and creeping back over seconds). In both
/// road models.
#[test]
fn a_braked_standing_bus_sways_back_as_an_unbraked_one() {
    for realistic in [false, true] {
        let (free, _) = sway_after_a_kick(realistic, 0.0);
        let (braked, sideways) = sway_after_a_kick(realistic, 20_000.0);
        let ((free_peak, free_past), (peak, past)) = (swing(&free), swing(&braked));
        assert!(free_past > 0.1 * free_peak, "{free_peak} {free_past}");
        assert!(
            (peak - free_peak).abs() < 0.02 * free_peak,
            "realistic {realistic}: leant {peak} braked, {free_peak} free"
        );
        assert!(
            (past - free_past).abs() < 0.05 * free_past,
            "realistic {realistic}: swung {past} past level braked, {free_past} free"
        );
        // its centre of gravity swings with the roll, but the bus does not walk away
        assert!(
            sideways.abs() < 0.001,
            "realistic {realistic}: moved {sideways} m sideways"
        );
    }
}

/// A braked bus at rest stands truly still: nudged (2 cm/s sideways and along, as a
/// passenger's push or the tyre model's own rounding might), the speed is gone within
/// moments, and from then on it does not move, in either road model.
#[test]
fn a_braked_bus_at_rest_stands_still_after_a_nudge() {
    for realistic in [false, true] {
        let mut rb = RigidBody::from_definition(&bus(), &[]);
        rb.realistic = realistic;
        rb.place(DVec3::ZERO, 0.0);
        let g = road(1e9, 0.0);
        run(&mut rb, 4.0, 0.0, 20_000.0, &g);
        let at = rb.position;
        rb.velocity.x += 0.02;
        rb.velocity.y += 0.02;
        run(&mut rb, 2.0, 0.0, 20_000.0, &g);
        let moved = (rb.position - at).truncate().length();
        let stopped = rb.position;
        let heading = rb.heading_pitch_bank().0;
        run(&mut rb, 30.0, 0.0, 20_000.0, &g);
        let then = (rb.position - stopped).truncate().length();
        // (headings either side of north: 359.99... and 0.0)
        let turned =
            ((rb.heading_pitch_bank().0 - heading + 540.0).rem_euclid(360.0) - 180.0).abs();
        // (0.6 / 68 µm in the 2 s of the nudge, then 0.6 / 16 µm in half a minute: OMSI 2's
        // model holding the body as a whole / the realistic one's tyres easing under it)
        assert!(
            moved < 1e-4 && then < 5e-5 && turned < 1e-4,
            "realistic {realistic}: moved {moved} m, then {then} m, turned {turned} deg"
        );
    }
}

/// A braked bus on a 6 % grade, swaying or not, does
/// not creep down it, in either road model.
#[test]
fn a_braked_bus_does_not_creep_down_a_grade() {
    for realistic in [false, true] {
        let mut rb = RigidBody::from_definition(&bus(), &[]);
        rb.realistic = realistic;
        rb.place(DVec3::new(0.0, 50.0, 4.0), 0.0);
        let g = ramp(0.06);
        run(&mut rb, 5.0, 0.0, 20_000.0, &g);
        let at = rb.position;
        rb.omega.y += 0.02;
        rb.omega.x += 0.02;
        run(&mut rb, 60.0, 0.0, 20_000.0, &g);
        let moved = (rb.position - at).truncate().length();
        assert!(moved < 0.001, "realistic {realistic}: crept {moved} m");
    }
}

/// Where the body's points over its tyres' patches are, on average (world).
fn over_the_tyres(rb: &RigidBody) -> DVec3 {
    let n = rb.wheels.len() as f64;
    rb.wheels
        .iter()
        .map(|w| {
            let down = Vec3::Z * (w.radius + w.compression);
            rb.position + rb.orientation.mul_vec3(w.attach - rb.cog - down).as_dvec3()
        })
        .sum::<DVec3>()
        / n
}

/// A braked bus on a 6 % grade that kneels: its door side's springs let go by half over 3 s
/// (as a kneeling script lowers `Axle_Springfactor`), a slow roll of a few degrees all the
/// while; then it stands knelt. It does not creep down the grade, while kneeling or after, in
/// either road model, beyond a fraction of a millimetre as the load moves across, and then
/// holds: 0.27 mm kneeling and 0.04 mm in the half minute after in OMSI 2's model (which holds
/// the ground under the centre of gravity, at the mean height of the tyres' patches, and the
/// kneel moves that height), 0.31 and 0.04 mm in the realistic one (its tyres giving as
/// springs).
///
/// Measured over the tyres, along the road. Not at the centre of gravity: the kneel pitches
/// the body a little too, and with its tyres standing where they stand its centre of gravity,
/// high over them, swings along the road by that pitch times its height without the bus
/// moving at all. (The holds that took away speed alone held the centre of gravity instead,
/// and the tyres walked 1.07 mm under it.)
#[test]
fn a_braked_bus_kneeling_on_a_grade_does_not_creep() {
    for realistic in [false, true] {
        let mut rb = RigidBody::from_definition(&bus(), &[]);
        rb.realistic = realistic;
        rb.place(DVec3::new(0.0, 50.0, 4.0), 0.0);
        let g = ramp(0.06);
        let brake = 20_000.0;
        let brakes = vec![brake; rb.wheels.len()];
        run(&mut rb, 5.0, 0.0, brake, &g);
        let along = DVec3::new(0.0, 1.0, 0.06).normalize();
        let at = over_the_tyres(&rb);
        let (_, _, level) = rb.heading_pitch_bank();
        let mut slowest = f32::MAX;
        let kneel = 180;
        for i in 1..=kneel {
            let f = 1.0 - 0.5 * i as f32 / kneel as f32;
            for w in rb.wheels.iter_mut().filter(|w| w.attach.x > 0.0) {
                w.spring_factor = f;
            }
            rb.step(1.0 / 60.0, 0.0, &brakes, 0.0, &g);
            // (after the first half second, while the roll gets going)
            if i > 30 {
                slowest = slowest.min(rb.omega.y.abs());
            }
        }
        let knelt = (rb.heading_pitch_bank().2 - level).abs();
        // the bus rolled the whole time (faster than 0.03 deg/s), and it knelt
        assert!(
            slowest > 0.0005 && knelt > 1.5,
            "realistic {realistic}: knelt {knelt} deg, roll rate down to {slowest} rad/s"
        );
        let kneeling = (over_the_tyres(&rb) - at).dot(along);
        // the tyres settle under their new loads, and then the bus stands
        let after = over_the_tyres(&rb);
        run(&mut rb, 30.0, 0.0, brake, &g);
        let settling = (over_the_tyres(&rb) - after).dot(along);
        let settled = over_the_tyres(&rb);
        run(&mut rb, 30.0, 0.0, brake, &g);
        let standing = (over_the_tyres(&rb) - settled).dot(along);
        assert!(
            kneeling.abs() < 0.0005 && settling.abs() < 0.0001 && standing.abs() < 1e-6,
            "realistic {realistic}: crept {kneeling} m kneeling, {settling} m in the 30 s \
             after, {standing} m in the 30 s after those"
        );
    }
}

/// The SD200's file values (`MAN_SD77.bus`): a body lighter in pitch and roll than the test
/// bus's, on larger wheels.
pub(super) fn sd200() -> Vehicle {
    let axle = |long: f32, spring: f32, max_force: f32, driven: bool| Axle {
        long,
        max_width: 2.4,
        min_width: 1.76,
        wheel_diameter: 1.023,
        spring,
        max_force,
        damper: 20.0,
        driven,
        inertia_inv: 0.0,
    };
    Vehicle {
        mass: 10.9,
        moment_of_inertia: [300.0, 80.0, 300.0],
        cog_height: 1.3,
        rolling_resistance: 1000.0,
        rot_pnt_long: -2.577,
        inv_min_turn_radius: 0.13,
        axles: vec![
            axle(2.943, 240.0, 90.0, false),
            axle(-2.577, 280.0, 116.0, true),
        ],
        bounding_box: Some([2.5, 11.46, 3.76, 0.0, -0.01, 2.29]),
        ..Default::default()
    }
}

/// The NG272's front section, from its file values (`MAN_GN92_main.bus`); its rear section
/// hangs on it as `ng272_rear`. Its stock scripts kneel it, as the NL202's do.
pub(super) fn ng272() -> Vehicle {
    let axle = |long: f32, max_width: f32, min_width: f32, spring: f32, max_force: f32| Axle {
        long,
        max_width,
        min_width,
        wheel_diameter: 0.94,
        spring,
        max_force,
        damper: 20.0,
        driven: false,
        inertia_inv: 0.0,
    };
    Vehicle {
        mass: 8.0,
        moment_of_inertia: [500.0, 200.0, 500.0],
        cog_height: 1.2,
        rolling_resistance: 900.0,
        rot_pnt_long: -2.7,
        inv_min_turn_radius: 0.13,
        axles: vec![
            axle(3.238, 2.25, 1.76, 240.0, 90.0),
            axle(-2.637, 2.4, 1.2, 280.0, 116.0),
        ],
        bounding_box: Some([2.5, 11.37, 3.76, 0.0, -0.05, 2.28]),
        ..Default::default()
    }
}

/// The NG272's rear section as the front section feels it at its coupling, from its file
/// values (`MAN_GN92_trail.bus`: 7.2 t, its one axle driven, 0.387 m behind its centre of
/// gravity and 4.556 m behind the joint) as the game hangs it on: its weight on the joint
/// is the share of it ahead of its axle (`trailer::joint_load`: 6.0 kN), the rest on its axle.
/// `brake`: what its axle's brake holds (N), on top of its rolling resistance.
pub(super) fn ng272_rear(brake: f32) -> CoupledPart {
    let weight = 7200.0 * 9.81;
    let joint = weight * 0.387 / 4.556;
    CoupledPart {
        point: Vec3::new(0.0, -4.331, 0.315),
        dir: Vec3::Y,
        mass: 7200.0,
        driven_wheels: 2,
        radius: 0.47,
        driven_load: weight - joint,
        brake: brake + 500.0,
        rolling: 500.0,
        load: weight - joint,
        joint_load: joint,
        lever: 0.315 / 4.556,
        spin: 0.0,
        slipping: false,
        inertia_inv: DEFAULT_INERTIA_INV,
        side: Vec3::ZERO,
    }
}

/// A braked bus at a stop that sways, after a jolt about its length or across it, comes to
/// rest: the sway dies out as it does on a free bus, and nothing keeps it going at some small
/// rate (a gate on the sway's rate kept the SD200's body pitching at 0.00016 rad/s after a
/// kick, without end). In both road models, for the test bus and the SD200.
#[test]
fn a_braked_standing_bus_comes_to_rest() {
    for realistic in [false, true] {
        for (name, def) in [("test bus", bus()), ("SD200", sd200())] {
            for (roll, pitch) in [(0.02, 0.0), (0.0, 0.02)] {
                let mut rb = RigidBody::from_definition(&def, &[]);
                rb.realistic = realistic;
                rb.place(DVec3::ZERO, 0.0);
                let g = road(1e9, 0.0);
                run(&mut rb, 4.0, 0.0, 20_000.0, &g);
                rb.omega.y += roll;
                rb.omega.x += pitch;
                run(&mut rb, 20.0, 0.0, 20_000.0, &g);
                let brakes = vec![20_000.0; rb.wheels.len()];
                let mut rate = 0.0f32;
                for _ in 0..300 {
                    rb.step(1.0 / 60.0, 0.0, &brakes, 0.0, &g);
                    rate = rate.max(rb.omega.x.abs().max(rb.omega.y.abs()));
                }
                assert!(
                    rate < 1e-5,
                    "realistic {realistic}, {name}, kick {roll} / {pitch}: still swaying at \
                     {rate} rad/s"
                );
            }
        }
    }
}

/// Setts as a cobble texture's `.surf` map lays them under a flat road face (such as
/// `str_kopfgr01.bmp.surf`): a red value per texel of a few centimetres, spread over most of
/// the range (43 to 255 there), filtered between four texels, the ground moved by 0.02 ×
/// (2·red − 1) m as `HeightMap::lift` reads it. `seed` picks the pattern.
fn setts(seed: u64) -> impl Fn(f64, f64, f64) -> GroundProbe {
    // (128 texels over a tile 4 m across and 5 m along)
    let (dx, dy) = (4.0 / 128.0, 5.0 / 128.0);
    move |x, y, top| {
        let red = |i: i64, j: i64| {
            let mut h = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
                ^ (j as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
                ^ seed;
            h ^= h >> 31;
            h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
            h ^= h >> 29;
            0.17 + 0.83 * ((h >> 11) as f64 / (1u64 << 53) as f64)
        };
        let (u, v) = (x / dx, y / dy);
        let (i, j) = (u.floor() as i64, v.floor() as i64);
        let (fu, fv) = (u - u.floor(), v - v.floor());
        let r = (red(i, j) * (1.0 - fu) + red(i + 1, j) * fu) * (1.0 - fv)
            + (red(i, j + 1) * (1.0 - fu) + red(i + 1, j + 1) * fu) * fv;
        let z = 0.02 * (2.0 * r - 1.0);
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

/// A braked bus that kneels on setts comes to rest: the ground under each strut changes by
/// millimetres from one texel to the next, and the point it is read at moves sideways with
/// the roll, but the sway the kneel starts still dies out - below 0.0001 rad/s within 10 s
/// of the kneel (6.6-6.7 s for the test bus, 6.0-6.1 s for the NG272, in either road model) and
/// at rest from 20 s on (rates of 0.3 µrad/s and less). In both
/// road models, for the test bus (the NL202's file values) and the NG272 (its front section with
/// the rear section hung on it), both of which kneel in their stock scripts, on three patterns
/// of stones.
#[test]
fn a_braked_bus_kneeling_on_setts_comes_to_rest() {
    for realistic in [false, true] {
        for (name, def, rear) in [("test bus", bus(), false), ("NG272", ng272(), true)] {
            for seed in [1, 2, 3] {
                let mut rb = RigidBody::from_definition(&def, &[]);
                rb.realistic = realistic;
                if rear {
                    rb.coupled = vec![ng272_rear(20_000.0)];
                }
                rb.place(DVec3::ZERO, 0.0);
                let g = setts(seed);
                let brakes = vec![20_000.0; rb.wheels.len()];
                run(&mut rb, 6.0, 0.0, 20_000.0, &g);
                let kneel = 180;
                for i in 1..=kneel {
                    let f = 1.0 - 0.5 * i as f32 / kneel as f32;
                    for w in rb.wheels.iter_mut().filter(|w| w.attach.x > 0.0) {
                        w.spring_factor = f;
                    }
                    rb.step(1.0 / 60.0, 0.0, &brakes, 0.0, &g);
                }
                let (mut swaying, mut late) = (0.0f32, 0.0f32);
                for i in 0..30 * 60 {
                    rb.step(1.0 / 60.0, 0.0, &brakes, 0.0, &g);
                    let rate = rb.omega.x.abs().max(rb.omega.y.abs());
                    if i >= 10 * 60 {
                        swaying = swaying.max(rate);
                    }
                    if i >= 20 * 60 {
                        late = late.max(rate);
                    }
                }
                assert!(
                    swaying < 1e-4 && late < 2e-6,
                    "realistic {realistic}, {name}, setts {seed}: swaying at {swaying} rad/s \
                     10 s after the kneel, {late} rad/s from 20 s on"
                );
            }
        }
    }
}
