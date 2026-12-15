//! A fixed workload for the rigid-body step, to compare builds by time or by instruction count
//! (`valgrind --tool=callgrind`): a two-axle and a three-axle bus, settled, then driven through
//! a weave of steering at 40 km/h over a road with a kerb-like step, on OMSI 2's suspension.
//!
//! `cargo run --release -p omsi-sim --example rigid_bench -- [seconds] [buses]`

use glam::{DVec3, Vec3};
use omsi_sim::rigid::{GroundProbe, RigidBody};
use omsi_vehicle::Vehicle;
use omsi_vehicle::vehicle::Axle;
use std::time::Instant;

fn axle(long: f32, spring: f32, max_force: f32, driven: bool) -> Axle {
    Axle {
        long,
        max_width: 2.4,
        min_width: 1.76,
        wheel_diameter: 0.94,
        spring,
        max_force,
        damper: 20.0,
        driven,
        inertia_inv: 0.0,
    }
}

fn two_axle() -> Vehicle {
    Vehicle {
        mass: 10.2,
        moment_of_inertia: [600.0, 90.0, 400.0],
        cog_height: 1.2,
        rolling_resistance: 1000.0,
        rot_pnt_long: -2.7,
        inv_min_turn_radius: 0.13,
        axles: vec![
            axle(3.238, 240.0, 90.0, false),
            axle(-2.637, 280.0, 116.0, true),
        ],
        bounding_box: Some([2.472, 11.663, 2.491, 0.0, 0.001, 1.622]),
        ..Default::default()
    }
}

fn three_axle() -> Vehicle {
    Vehicle {
        mass: 16.5,
        moment_of_inertia: [900.0, 120.0, 800.0],
        cog_height: 1.3,
        rolling_resistance: 1400.0,
        rot_pnt_long: -3.4,
        inv_min_turn_radius: 0.1,
        axles: vec![
            axle(4.2, 260.0, 100.0, false),
            axle(-2.8, 300.0, 120.0, true),
            axle(-4.1, 260.0, 100.0, false),
        ],
        bounding_box: Some([2.55, 13.5, 3.0, 0.0, 0.0, 1.6]),
        ..Default::default()
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let seconds: f32 = args.next().and_then(|v| v.parse().ok()).unwrap_or(60.0);
    let buses: usize = args.next().and_then(|v| v.parse().ok()).unwrap_or(8);
    // a road with a 6 cm step every 25 m across its whole width
    let road = |_x: f64, y: f64, top: f64| {
        let z = if y.rem_euclid(25.0) < 3.0 { 0.06 } else { 0.0 };
        if z <= top {
            GroundProbe {
                below: Some(z),
                above: None,
            }
        } else {
            GroundProbe {
                below: Some(0.0),
                above: Some(z),
            }
        }
    };
    let defs = [two_axle(), three_axle()];
    let mut bodies: Vec<RigidBody> = (0..buses)
        .map(|i| {
            let mut rb = RigidBody::from_definition(&defs[i % 2], &[]);
            rb.place(DVec3::new(i as f64 * 10.0, 0.0, 0.0), 0.0);
            rb
        })
        .collect();
    let dt = 1.0 / 60.0;
    let start = Instant::now();
    let frames = (seconds / dt) as usize;
    for (i, rb) in bodies.iter_mut().enumerate() {
        let brakes = vec![0.0; rb.wheels.len()];
        for _ in 0..60 {
            rb.step(dt, 0.0, &brakes, 0.0, &road);
        }
        rb.velocity = rb.orientation.mul_vec3(Vec3::Y) * (40.0 / 3.6);
        let _ = i;
    }
    for f in 0..frames {
        let t = f as f32 * dt;
        let steer = (t * 0.7).sin() * 0.4;
        for rb in bodies.iter_mut() {
            let speed = rb.forward_speed();
            let torque = if speed < 40.0 / 3.6 { 6000.0 } else { 0.0 };
            let brakes = vec![if speed > 45.0 / 3.6 { 3000.0 } else { 0.0 }; rb.wheels.len()];
            rb.step(dt, torque, &brakes, steer, &road);
        }
    }
    let elapsed = start.elapsed();
    let mut check = 0.0f64;
    for rb in &bodies {
        let o = rb.origin();
        check += o.x + o.y + o.z;
    }
    println!(
        "{} bodies x {} frames: {:.1} ms ({:.2} us/body-frame), checksum {:.6}",
        buses,
        frames,
        elapsed.as_secs_f64() * 1e3,
        elapsed.as_secs_f64() * 1e6 / (buses * frames) as f64,
        check
    );
}
