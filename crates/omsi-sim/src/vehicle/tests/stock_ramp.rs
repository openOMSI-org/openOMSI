//! The stock MANs' ramp as the driver of a timetable bus works it.

use super::*;

/// The stock MANs themselves: out with the middle door open, in again before they go.
#[test]
#[ignore = "needs the original OMSI 2 install (OMSI_ROOT)"]
fn the_ramps_of_the_stock_mans_come_out_and_go_in() {
    let root = original_root();
    for name in ["MAN_EN92_main.bus", "MAN_GN92_main.bus"] {
        let file = root.join("Vehicles/MAN_NL_NG").join(name);
        require_content(&[&file]);
        let ty = Arc::new(VehicleType::load(&root, &file).unwrap());
        let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
        v.stock_ramp.wanted = true;
        let mut run = |at_station: i32, until: &dyn Fn(&VehicleInstance) -> bool| {
            let frame = AiFrame {
                at_station,
                ..Default::default()
            };
            (0..1200).position(|_| {
                v.update_ai(0.05, &frame);
                v.work_stock_ramp();
                until(&v)
            })
        };
        let is = |v: &VehicleInstance, name: &str| v.var(name).unwrap();
        let out = run(1, &|v| is(v, "ramp_pos") > 0.995 && is(v, "door_2") > 0.5);
        let gone = run(-1, &|v| v.station_released() && !v.stock_ramp_out());
        println!("{name}: out after {out:?}, away after {gone:?} frames of 0.05 s");
        assert!(out.is_some() && gone.is_some(), "{name}: {out:?} {gone:?}");
    }
}
