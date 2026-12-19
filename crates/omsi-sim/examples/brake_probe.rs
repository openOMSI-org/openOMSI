//! A vehicle (and the sections coupled behind it) on a flat road, rolling at a speed and then
//! braked hard by its own scripts: the front body's pitch and each wheel's spring
//! compression, load and `achse_maxforce` over time. Shows whether the front dives past what
//! its springs can carry.
//!
//! usage: brake_probe <content root> <front.bus> [kmh] [seconds]
use glam::Vec3;
use omsi_sim::{Controls, VehicleHost, VehicleInstance, VehicleType};
use std::path::PathBuf;
use std::sync::Arc;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let root = PathBuf::from(&a[1]);
    let bus = PathBuf::from(&a[2]);
    let kmh: f32 = a.get(3).and_then(|v| v.parse().ok()).unwrap_or(50.0);
    let secs: f32 = a.get(4).and_then(|v| v.parse().ok()).unwrap_or(6.0);
    omsi_cfg::add_content_root(root.clone());
    let ty = Arc::new(VehicleType::load(&root, &bus).expect("front"));
    let mut v = VehicleInstance::new(ty.clone(), VehicleHost::new(Default::default()));
    // the coupled sections, as the file chains them
    let mut next = ty.def.couple_back.clone();
    while let Some((file, reversed)) = next {
        let path = bus.parent().unwrap().join(&file);
        let t = Arc::new(VehicleType::load(&root, &path).expect("coupled section"));
        next = t.def.couple_back.clone();
        v.attach_trailer_ex(t, reversed);
    }
    v.contact = Some(Arc::new(|_x: f64, _y: f64, _top: f64| {
        omsi_sim::rigid::GroundProbe {
            below: Some(0.0),
            above: None,
        }
    }));
    v.enable_rigid_body();
    let dt = 1.0 / 60.0;
    let speed = kmh / 3.6;
    let air = |v: &mut VehicleInstance| {
        for name in [
            "bremse_p_Tank01",
            "bremse_p_Tank02",
            "bremse_p_Tank03",
            "bremse_p_Tank04",
            "bremse_p_Tank05",
            "bremse_p_Tank06",
        ] {
            v.set_var(name, 1_000_000.0);
        }
    };
    println!(
        "{} + {} coupled; mass {:.1} t",
        ty.def.type_name,
        v.trailers.len(),
        ty.def.mass
    );
    for i in 0..((2.0 + secs) / dt) as usize {
        let t = i as f32 * dt;
        air(&mut v);
        // (standing until 1.0 s, set rolling once, then rolling free until the brake at 2.0 s)
        if (1.0..1.0 + dt * 0.5).contains(&t) {
            if let Some(rb) = v.rigid.as_mut() {
                rb.velocity = rb.orientation.mul_vec3(Vec3::Y) * speed;
                for w in rb.wheels.iter_mut() {
                    w.spin = speed / w.radius;
                }
            }
        }
        v.set_controls(Controls {
            brake: if t >= 2.0 { 1.0 } else { 0.0 },
            ..Default::default()
        });
        v.update(dt);
        if i % 15 == 0 && t >= 0.75 {
            let rb = v.rigid.as_ref().unwrap();
            let (_, pitch, _) = rb.heading_pitch_bank();
            let wheels: Vec<String> = rb
                .wheels
                .iter()
                .map(|w| {
                    format!(
                        "y{:+.1} c{:+.3} {:.0}/{:.0}kN",
                        w.attach.y,
                        w.compression,
                        w.load / 1000.0,
                        w.max_force / 1000.0
                    )
                })
                .collect();
            println!(
                "t {:4.2} v {:5.1} km/h pitch {:+.2}° z {:+.3} brake {:.0} | {}",
                t - 2.0,
                rb.forward_speed() * 3.6,
                pitch,
                v.position.z,
                v.var("Brakeforce").unwrap_or(f32::NAN),
                wheels.join(" | ")
            );
        }
    }
}
