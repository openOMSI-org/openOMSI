//! Trains with bogie frames, which nobody rides in, between their cars.

use super::*;

#[test]
fn the_cars_behind_a_bogie_frame_take_passengers_too() {
    // car, bogie frame without a cabin, car, and one more frame at the end
    let dir = std::env::temp_dir().join(format!("omsi-humans-frame-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
    write(
        "paths.cfg",
        "[pathpnt]\n1.2\n3\n0.4\n[pathpnt]\n0\n3\n0.5\n[pathlink]\n0\n1\n",
    );
    write(
        "cabin.cfg",
        "[entry]\n0\n[exit]\n0\n[passpos]\n-0.5\n-2\n1.0\n0.45\n0\n",
    );
    let car = omsi_vehicle::Vehicle {
        path: dir.join("tram.bus"),
        passenger_cabin: Some("cabin.cfg".into()),
        paths: Some("paths.cfg".into()),
        bounding_box: Some([2.4, 10.0, 3.0, 0.0, 0.0, 1.5]),
        ..Default::default()
    };
    let frame = omsi_vehicle::Vehicle {
        path: dir.join("frame.bus"),
        ..Default::default()
    };
    let at = |y: f32| Vec3::new(0.0, y, 0.0);
    let cabin = Cabin::load_train(&[
        (&car, Vec3::ZERO, f32::INFINITY, false),
        (&frame, at(-6.0), -5.5, false),
        (&car, at(-12.0), -6.5, false),
        (&frame, at(-18.0), -17.5, false),
    ])
    .expect("cabin");
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(cabin.parts.len(), 3, "the frame at the end is left out");
    assert_eq!(
        (cabin.groups, cabin.entries.len(), cabin.seats.len()),
        (2, 2, 2)
    );
    let door = &cabin.entries[1];
    assert_eq!(
        door.part,
        (2, 0),
        "it opens by the third vehicle's own script"
    );
    assert!((door.inside - Vec3::new(1.2, -9.0, 0.4)).length() < 1e-4);
    // nothing of the cabin belongs to the frame: the car behind it begins where that did
    assert_eq!(cabin.parts[1].joint_y, cabin.parts[2].joint_y);
}
