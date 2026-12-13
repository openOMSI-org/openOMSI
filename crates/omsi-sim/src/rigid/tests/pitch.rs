use super::*;

/// The body's pitch (degrees, nose up positive) less the tilt of the road's unevenness
/// between its front and rear tyres, which the springs follow.
fn pitch_over_the_road(rb: &RigidBody) -> f32 {
    let at = |front: bool| {
        let w: Vec<&RigidWheel> = rb
            .wheels
            .iter()
            .filter(|w| (w.attach.y > 0.0) == front)
            .collect();
        let n = w.len().max(1) as f32;
        (
            w.iter().map(|w| w.rough).sum::<f32>() / n,
            w.iter().map(|w| w.attach.y).sum::<f32>() / n,
        )
    };
    let ((zf, yf), (zr, yr)) = (at(true), at(false));
    rb.heading_pitch_bank().1 - ((zf - zr) / (yf - yr)).atan().to_degrees()
}

/// The body's pitch (degrees, nose down positive) and the deceleration (m/s²) while a bus
/// that rolls at 25 m/s brakes with `brake` N on every wheel: the pitch over the second to
/// the fifth second of the braking, against where it rolled in the four seconds before.
/// (Four seconds, a hundred metres of road and more, so that the realistic road's
/// unevenness, which rocks the body a little as it passes, evens out.)
fn braking_pitch(realistic: bool, brake: f32) -> (f32, f32) {
    const V: f32 = 25.0;
    const FRAMES: usize = 4 * 60;
    let mut rb = RigidBody::from_definition(&bus(), &[]);
    rb.realistic = realistic;
    rb.place(DVec3::ZERO, 0.0);
    let g = road(1e9, 0.0);
    run(&mut rb, 3.0, 0.0, 0.0, &g);
    rb.velocity = rb.orientation.mul_vec3(Vec3::Y) * V;
    for w in rb.wheels.iter_mut() {
        w.spin = V / w.radius;
    }
    run(&mut rb, 1.0, 0.0, 0.0, &g);
    let mut rolling = 0.0;
    for _ in 0..FRAMES {
        rb.step(1.0 / 60.0, 0.0, &[0.0; 4], 0.0, &g);
        rolling += pitch_over_the_road(&rb) / FRAMES as f32;
    }
    run(&mut rb, 1.0, 0.0, brake, &g);
    let (v0, mut pitch) = (rb.velocity.length(), 0.0);
    let brakes = vec![brake; rb.wheels.len()];
    for _ in 0..FRAMES {
        rb.step(1.0 / 60.0, 0.0, &brakes, 0.0, &g);
        pitch += rolling - pitch_over_the_road(&rb);
    }
    let secs = FRAMES as f32 / 60.0;
    (pitch / FRAMES as f32, (v0 - rb.velocity.length()) / secs)
}

/// Braking pitches the body by the tyres' pull at their patches about the centre of
/// gravity's height, and no further: in the realistic model a bus braking at 3 m/s² dips
/// as its springs and that lever say (m a h / the pitch stiffness of the springs), not by
/// the wheels' radius more. OMSI 2's model keeps Omsi.exe's longer lever.
#[test]
fn braking_pitches_the_body_about_the_centre_of_gravitys_height() {
    let (real, a_real) = braking_pitch(true, 8_000.0);
    let (omsi, a_omsi) = braking_pitch(false, 8_000.0);
    let mut rb = RigidBody::from_definition(&bus(), &[]);
    rb.place(DVec3::ZERO, 0.0);
    run(&mut rb, 3.0, 0.0, 0.0, &road(1e9, 0.0));
    let r = rb.wheels[0].radius;
    let ground = rb
        .wheels
        .iter()
        .map(|w| w.attach.z + w.compression - w.radius)
        .sum::<f32>()
        / rb.wheels.len() as f32;
    let h = rb.cog.z - ground;
    let k_pitch: f32 = rb
        .wheels
        .iter()
        .map(|w| w.spring * (w.attach.y - rb.cog.y).powi(2))
        .sum();
    // the pitch the springs give for a lever of `lever` m at the deceleration measured
    let springs = |lever: f32, a: f32| (rb.mass * a * lever / k_pitch).to_degrees();
    let (patch, hubs) = (springs(h, a_real), springs(h + r, a_omsi));
    assert!(
        (omsi - hubs).abs() < 0.05 * hubs,
        "OMSI 2: {omsi} deg, Omsi.exe's lever {hubs}"
    );
    // (the radius more would be 43 % more)
    assert!(
        (real - patch).abs() < 0.05 * patch,
        "realistic: {real} deg, the patch's lever {patch}"
    );
}
