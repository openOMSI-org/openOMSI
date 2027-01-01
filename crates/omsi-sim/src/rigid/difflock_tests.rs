use super::*;

fn two_axle_body() -> RigidBody {
    let mut def = omsi_vehicle::Vehicle::default();
    def.mass = 10.0;
    def.axles = vec![
        omsi_vehicle::Axle {
            long: 3.0,
            ..Default::default()
        },
        omsi_vehicle::Axle {
            long: -2.0,
            driven: true,
            ..Default::default()
        },
    ];
    RigidBody::from_definition(&def, &[])
}

#[test]
fn set_total_mass_preserves_loaded_passenger_offset() {
    let mut rb = two_axle_body();
    rb.set_load(&[(1000.0, Vec3::ZERO)]);
    assert!((rb.mass - 11_000.0).abs() < 1.0);
    rb.set_total_mass_kg(13_000.0);
    assert!((rb.mass - 13_000.0).abs() < 1.0);
    assert!((rb.load_kg() - 1000.0).abs() < 1.0);
    rb.set_load(&[]);
    assert!((rb.mass - 12_000.0).abs() < 1.0);
}

#[test]
fn difflock_transfers_drive_and_equalizes_wheel_spin() {
    let mut rb = two_axle_body();
    rb.set_difflock(1, 1.0);
    assert_eq!(rb.difflock(1), 1.0);
    assert_eq!(rb.difflock(0), 0.0);

    let contact = |wheel: usize, mu: f32, drive: f32| Contact {
        r: Vec3::ZERO,
        fwd: Vec3::Y,
        right: Vec3::X,
        base: Vec3::ZERO,
        drive,
        brake: 0.0,
        braked: false,
        grip: 1000.0,
        mu,
        v_long: 0.0,
        slide_across: None,
        lateral: true,
        wheel: Some(wheel),
        lift: 0.0,
    };
    let mut contacts = vec![contact(2, 0.1, 500.0), contact(3, 0.9, 500.0)];
    rb.apply_difflock_drive(&mut contacts);
    assert!((contacts[0].drive - 100.0).abs() < 1e-3);
    assert!((contacts[1].drive - 900.0).abs() < 1e-3);

    rb.wheels[2].spin = 20.0;
    rb.wheels[3].spin = 4.0;
    rb.apply_difflock_spin();
    assert!((rb.wheels[2].spin - 12.0).abs() < 1e-4);
    assert!((rb.wheels[3].spin - 12.0).abs() < 1e-4);
}
