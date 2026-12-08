use super::*;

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
/// passenger's push or the tyre model's own rounding might), its tyres take the speed away
/// within moments, and from then on it does not move, in either road model.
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
        let turned = (rb.heading_pitch_bank().0 - heading).abs();
        // (2.5 / 16 um in the 2 s of the nudge, then 2.5 / 13 um in half a minute: the tyres
        // easing under it; OMSI 2's model / the realistic one)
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

/// A braked bus on a 6 % grade that kneels: its door side's springs let go by half over 3 s
/// (as a kneeling script lowers `Axle_Springfactor`), a slow roll of a few degrees all the
/// while, the bus held by its tyres alone; then it stands knelt. It does not creep down the grade, while kneeling or after, in either road model:
/// the tyres give elastically as the load moves across (0.12 mm kneeling and 0.03 mm in
/// the half minute after in OMSI 2's model, 0.07 and 0.02 mm in the realistic one), and then
/// hold. (Measured along the road, so that the body sinking towards it does not count.)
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
        let at = rb.position;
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
        let kneeling = (rb.position - at).dot(along);
        // the tyres settle under their new loads, and then the bus stands
        let after = rb.position;
        run(&mut rb, 30.0, 0.0, brake, &g);
        let settling = (rb.position - after).dot(along);
        let settled = rb.position;
        run(&mut rb, 30.0, 0.0, brake, &g);
        let standing = (rb.position - settled).dot(along);
        assert!(
            kneeling.abs() < 0.0005 && settling.abs() < 0.0001 && standing.abs() < 1e-6,
            "realistic {realistic}: crept {kneeling} m kneeling, {settling} m in the 30 s \
             after, {standing} m in the 30 s after those"
        );
    }
}

/// The SD200's file values (`MAN_SD77.bus`): a body lighter in pitch and roll than the test
/// bus's, on larger wheels.
fn sd200() -> Vehicle {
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
/// of the kneel (7 / 8 s for the test bus / the SD200 in the realistic model, 5 s in OMSI 2's)
/// and at rest from 20 s on (rates of 0.4 µrad/s and less, the tyres easing under it). In
/// both road models, for the test bus and the SD200, on three patterns of stones.
#[test]
fn a_braked_bus_kneeling_on_setts_comes_to_rest() {
    for realistic in [false, true] {
        for (name, def) in [("test bus", bus()), ("SD200", sd200())] {
            for seed in [1, 2, 3] {
                let mut rb = RigidBody::from_definition(&def, &[]);
                rb.realistic = realistic;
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
