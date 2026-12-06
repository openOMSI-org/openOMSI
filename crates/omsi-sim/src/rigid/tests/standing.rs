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
            (rb.heading_pitch_bank().2 - before) as f32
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

/// A braked bus at rest still stands truly still: a drift of its tyres (here a nudge of
/// 2 cm/s sideways and along) is taken away, in both road models. The nudge sets the body
/// swaying a little, and while it sways the settling leaves it to the tyres; from the first
/// step it is at rest again the settling takes the ground's drift away whole.
#[test]
fn a_braked_bus_at_rest_loses_a_drift_at_once() {
    for realistic in [false, true] {
        let mut rb = RigidBody::from_definition(&bus(), &[]);
        rb.realistic = realistic;
        rb.place(DVec3::ZERO, 0.0);
        let g = road(1e9, 0.0);
        run(&mut rb, 4.0, 0.0, 20_000.0, &g);
        rb.velocity.x += 0.02;
        rb.velocity.y += 0.02;
        let brakes = vec![20_000.0; rb.wheels.len()];
        // (the first step after which the body is at rest)
        let at_rest = (1..=60).find(|_| {
            rb.step(1.0 / 60.0, 0.0, &brakes, 0.0, &g);
            rb.omega.x.abs().max(rb.omega.y.abs()) <= settle::SWAYING
        });
        let frame = at_rest.expect("still swaying after a second");
        assert!(
            frame <= 30,
            "realistic {realistic}: swaying for {frame} frames"
        );
        // One frame more, so that the settling saw the body at rest: the frame's damping of
        // the roll comes after it and leaves ~0.01 mm/s of the 20 mm/s nudge.
        rb.step(1.0 / 60.0, 0.0, &brakes, 0.0, &g);
        let d = rb.ground_drift();
        let drift = Vec3::new(d.x, d.y, 0.0).length();
        assert!(
            drift < 5e-5,
            "realistic {realistic}: still drifting {drift} m/s"
        );
        assert_eq!(rb.omega.z, 0.0);
    }
}

/// What the settling is there for stays: a braked bus on a 6 % grade, swaying or not, does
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
/// while, so the settling leaves the bus to its tyres for the whole kneel; then it stands
/// knelt. It does not creep down the grade, while kneeling or after, in either road model:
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
        // the bus rolled the whole time, so the settling stayed off, and it knelt
        assert!(
            slowest > settle::SWAYING && knelt > 1.5,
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
