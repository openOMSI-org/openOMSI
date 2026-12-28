use super::*;

/// How far ahead of the model's origin the bus turns, at walking pace on full lock.
fn measured_pivot(def: &Vehicle) -> f32 {
    let mut rb = RigidBody::from_definition(def, &[]);
    rb.place(DVec3::ZERO, 0.0);
    let ground = road(1e9, 0.0);
    run(&mut rb, 2.0, 0.0, 0.0, &ground);
    for _ in 0..600 {
        let torque = (1.4 - rb.forward_speed()) * rb.mass + rb.rolling_resistance * 0.5;
        rb.step(1.0 / 60.0, torque, &[0.0; 6], 1.0, &ground);
    }
    let velocity = rb.orientation.inverse().mul_vec3(rb.velocity);
    assert!(rb.holding && velocity.y > 1.0, "{velocity}");
    rb.cog.y + velocity.x / rb.omega.z
}

/// #4103: a three-axle bus whose box lies 1 m back swung its tail out half as far again as in OMSI 2.
#[test]
fn the_bus_turns_about_a_line_counted_from_its_centre() {
    let mut def = bus();
    let axle = |long: f32, spring: f32, driven: bool| omsi_vehicle::Axle {
        long,
        spring,
        driven,
        ..def.axles[0].clone()
    };
    def.axles = vec![
        axle(2.5821, 280.0, false),
        axle(-2.8251, 450.0, true),
        axle(-4.3226, 150.0, false),
    ];
    def.rot_pnt_long = -1.8251;
    def.inv_min_turn_radius = 0.161;
    def.cog = None;
    def.bounding_box = Some([2.5, 12.0, 3.76, 0.0, -1.0, 2.28]);
    let pivot = measured_pivot(&def);
    assert!((pivot + 2.8251).abs() < 0.1, "{pivot}");

    // a `[cog]` counts before the box
    def.cog = Some([0.0, -0.5, 1.2]);
    let pivot = measured_pivot(&def);
    assert!((pivot + 2.3251).abs() < 0.1, "{pivot}");
}
