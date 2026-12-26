use super::*;

/// In the OMSI 2 model each tyre grips as OMSI's friction has it for the surface under it:
/// in the rain a road whose texture gets wet (`[moisture]`) holds 0.73, one that does not
/// 0.78, a road frozen over 0.2 - and a bus braking hard on it stops the later for it. A
/// body nothing set the weather of holds its `friction`.
#[test]
fn each_tyre_grips_as_omsi_s_friction_has_it_for_its_surface() {
    use crate::vehicle::weather::{GroundWeather, SURFACE_MOISTURE, omsi_body_mu};
    let g = road(1e9, 0.0);
    let rain = GroundWeather {
        temperature: 10.0,
        raining: true,
        ground_moisture: 255.0,
        standing_water: 0.0,
        snow_on_road: false,
    };
    let frost = GroundWeather {
        temperature: -10.0,
        raining: false,
        ..rain
    };
    // the distance braking hard from 15 m/s, and the grip each tyre had
    let stop = |ground: Option<GroundWeather>, flags: u8| {
        let mut rb = RigidBody::from_definition(&bus(), &[]);
        rb.realistic = false;
        rb.place(DVec3::ZERO, 0.0);
        run(&mut rb, 1.0, 0.0, 0.0, &g);
        rb.ground = ground;
        rb.friction = ground.as_ref().map_or(0.85, omsi_body_mu);
        for w in &mut rb.wheels {
            w.surface_flags = flags;
        }
        rb.velocity = rb.orientation.mul_vec3(Vec3::Y) * 15.0;
        for w in rb.wheels.iter_mut() {
            w.spin = 15.0 / w.radius;
        }
        let y0 = rb.position.y;
        let mut mu = 0.0;
        for _ in 0..1200 {
            rb.step(1.0 / 60.0, 0.0, &vec![60_000.0; rb.wheels.len()], 0.0, &g);
            mu = rb.friction * rb.wheels[0].mu_scale;
            if rb.forward_speed() < 0.05 {
                break;
            }
        }
        ((rb.position.y - y0) as f32, mu)
    };
    let (bare, bare_mu) = stop(None, SURFACE_MOISTURE);
    let (dry, dry_mu) = stop(Some(rain), 0);
    let (wet, wet_mu) = stop(Some(rain), SURFACE_MOISTURE);
    let (ice, ice_mu) = stop(Some(frost), SURFACE_MOISTURE);
    assert!((bare_mu - 0.85).abs() < 1e-5, "{bare_mu}");
    assert!((dry_mu - 0.78).abs() < 1e-5, "{dry_mu}");
    assert!((wet_mu - 0.73).abs() < 1e-5, "{wet_mu}");
    assert!((ice_mu - 0.2).abs() < 1e-5, "{ice_mu}");
    assert!(
        bare < dry && dry < wet && wet * 2.0 < ice,
        "stopped in {bare} m (0.85), {dry} m (0.78), {wet} m (0.73), {ice} m (ice)"
    );
}
