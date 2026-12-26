use super::*;

/// A bus with a part coupled behind, rolling free through a bend, slows down on its tyres
/// like the bus alone: the pull of the bend gives the train no speed. Taken along the body's
/// length, the towed mass let the bend push the train on - 8 m/s in, 8.8 out.
#[test]
fn a_towed_part_rolling_free_through_a_bend_gains_no_speed() {
    let g = road(1e9, 0.0);
    let part = CoupledPart {
        point: Vec3::new(0.0, -5.2, 0.5),
        dir: Vec3::Y,
        mass: 7200.0,
        driven_wheels: 0,
        radius: 0.47,
        driven_load: 0.0,
        brake: 0.0,
        rolling: 0.0,
        load: 60000.0,
        joint_load: 6000.0,
        lever: 0.0,
        spin: 0.0,
        slipping: false,
        inertia_inv: DEFAULT_INERTIA_INV,
        side: Vec3::ZERO,
    };
    for (steer, fps) in [(1.0f32, 60.0f32), (-0.4, 60.0), (1.0, 30.0), (0.6, 144.0)] {
        let mut def = bus();
        def.rolling_resistance = 0.0;
        let mut rb = RigidBody::from_definition(&def, &[]);
        rb.friction = 0.85;
        rb.place(DVec3::ZERO, 0.0);
        rb.coupled = vec![part];
        let brakes = vec![0.0; rb.wheels.len()];
        run(&mut rb, 2.0, 0.0, 0.0, &g);
        rb.velocity = rb.orientation.mul_vec3(Vec3::Y) * 8.0;
        let mut top = 0.0f32;
        for _ in 0..(15.0 * fps) as usize {
            rb.step(1.0 / fps, 0.0, &brakes, steer, &g);
            top = top.max(rb.velocity.length());
        }
        assert!(
            top <= 8.0 + 1e-3 && rb.velocity.length() < 7.9,
            "steer {steer} at {fps} fps: up to {top} m/s, {} at the end",
            rb.velocity.length()
        );
    }
}
