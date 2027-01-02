use super::*;
use crate::collision::Obb;
use crate::vehicle::Sensed;

const LIST: &str = "BSM_Sensor1\nBSM_Sensor1_Dist\nBSM_Sensor1_Type\n\
    BSM_Sensor1_X1\nBSM_Sensor1_Y1\nBSM_Sensor1_X2\nBSM_Sensor1_Y2\n\
    BSM_Sensor1_Width\nBSM_Sensor1_Section\n";

fn bus(varlist: &str) -> VehicleInstance {
    crate::timetable_run::tests::script_test_vehicle("{init}\n{end}\n", varlist, "")
}

/// At the right front wheel, looking 7 m back along the side.
fn place(b: &mut VehicleInstance) {
    for (name, value) in [
        ("X1", 1.6),
        ("Y1", 3.0),
        ("X2", 1.6),
        ("Y2", -4.0),
        ("Width", 0.7),
    ] {
        assert!(b.set_var(&format!("BSM_Sensor1_{name}"), value));
    }
}

fn thing(b: &VehicleInstance, x: f32, y: f32, z0: f64) -> Obb {
    let at = b.position
        + b.body_rotation()
            .transform_point3(Vec3::new(x, y, 0.0))
            .as_dvec3();
    Obb {
        z0: at.z + z0,
        z1: at.z + z0 + 1.0,
        ..Obb::point(at, 0.1)
    }
}

fn told(b: &VehicleInstance) -> [f32; 3] {
    ["", "_Dist", "_Type"].map(|n| b.var(&format!("BSM_Sensor1{n}")).unwrap())
}

#[test]
fn a_placed_sensor_sees_only_what_is_in_its_strip() {
    let mut b = bus(LIST);
    b.position = DVec3::new(1200.0, -340.0, 25.0);
    b.heading = 130.0;
    place(&mut b);
    let mut s = b.placed_sensors().unwrap();
    for (x, y, z0) in [
        (1.6, 5.0, 0.0),
        (2.6, 0.0, 0.0),
        (1.6, -5.0, 0.0),
        (1.6, 0.0, -0.8),
        (1.6, 0.0, 3.0),
    ] {
        s.see(&thing(&b, x, y, z0), Sensed::Person);
    }
    b.apply_placed_sensors(&s);
    assert_eq!(told(&b), [0.0; 3]);

    s.see(&thing(&b, 1.6, -3.0, 0.0), Sensed::Object);
    s.see(&thing(&b, 1.6, 0.0, 0.0), Sensed::Person);
    b.apply_placed_sensors(&s);
    let [on, distance, kind] = told(&b);
    assert_eq!((on, kind), (1.0, 3.0));
    assert!((distance - 2.9).abs() < 0.05, "{distance}");

    let clear = b.placed_sensors().unwrap();
    b.apply_placed_sensors(&clear);
    assert_eq!(told(&b), [0.0; 3]);
}

#[test]
fn a_sensor_that_is_not_placed_or_badly_placed_is_off() {
    let mut b = bus(LIST);
    assert!(b.placed_sensors().unwrap().area().is_none());
    for bad in [f32::NAN, f32::INFINITY] {
        place(&mut b);
        b.set_var("BSM_Sensor1_Y2", bad);
        assert!(b.placed_sensors().unwrap().area().is_none(), "{bad}");
    }
    place(&mut b);
    for bad in [3.0, -1.0, -0.5, 0.5, f32::NAN, f32::INFINITY] {
        b.set_var("BSM_Sensor1_Section", bad);
        assert!(b.placed_sensors().unwrap().area().is_none(), "{bad}");
    }
    b.set_var("BSM_Sensor1_Section", 0.0);
    b.set_var("BSM_Sensor1_Y2", -1.0e9);
    assert!(b.placed_sensors().unwrap().area().unwrap().radius() < 80.0);
}

#[test]
fn sensors_far_apart_do_not_widen_the_search() {
    let mut b = bus(&format!("{LIST}{}", LIST.replace("Sensor1", "Sensor2")));
    place(&mut b);
    let alone = b.placed_sensors().unwrap().area().unwrap().radius();
    for (x, y) in [(1.0e5, 0.0), (0.0, -31.0), (1.0e30, 1.0e30)] {
        for (name, value) in [("X1", x), ("Y1", y), ("X2", x), ("Y2", y + 7.0)] {
            b.set_var(&format!("BSM_Sensor2_{name}"), value);
        }
        let area = b.placed_sensors().unwrap().area().unwrap();
        assert_eq!(area.radius(), alone, "{x} {y}");
    }
    for (n, y1, y2) in [(1, 30.0, 1.0e9), (2, -30.0, -1.0e9)] {
        for (name, value) in [("X1", 0.0), ("Y1", y1), ("X2", 0.0), ("Y2", y2)] {
            b.set_var(&format!("BSM_Sensor{n}_{name}"), value);
        }
    }
    let widest = b.placed_sensors().unwrap().area().unwrap().radius();
    assert!(widest > alone && widest < 130.0, "{widest}");
}

#[test]
fn a_bus_that_reads_no_sensor_has_none() {
    let b = bus("BSM_Left\nBSM_Sensor1_X1\n");
    assert!(b.placed_sensors().is_none());
}
