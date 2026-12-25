//! `OMSI_DRIVE_TRACE=<csv>`: the columns of `tools/conformance` at every tick, the inputs and
//! the engine from the script variables an OMSI 2 plugin reads.

use std::io::Write;

pub(super) fn drive(v: &omsi_sim::VehicleInstance, t: f32) {
    static TRACE: std::sync::Mutex<Option<std::fs::File>> = std::sync::Mutex::new(None);
    let Some(path) = omsi_cfg::flags::OMSI_DRIVE_TRACE.var() else {
        return;
    };
    let mut f = TRACE.lock().unwrap_or_else(|e| e.into_inner());
    if f.is_none() {
        *f = std::fs::File::create(path).ok();
        if let Some(f) = f.as_mut() {
            let _ = writeln!(
                f,
                "t,speed_kmh,x,y,heading,throttle,brake,steering_deg,gear,rpm"
            );
        }
    }
    let Some(f) = f.as_mut() else { return };
    let var = |name: &str| v.var(name).map(|x| format!("{x:.4}")).unwrap_or_default();
    let steering = v
        .var("Axle_Steering_0_L")
        .zip(v.var("Axle_Steering_0_R"))
        .map(|(l, r)| format!("{:.4}", ((l + r) / 2.0).to_degrees()))
        .unwrap_or_default();
    let _ = writeln!(
        f,
        "{t:.4},{},{:.3},{:.3},{:.4},{},{},{steering},{},{}",
        var("Velocity_Ground"),
        v.position.x,
        v.position.y,
        v.heading,
        var("Throttle"),
        var("Brake"),
        var("antrieb_getr_aktugang"),
        var("engine_n"),
    );
}
