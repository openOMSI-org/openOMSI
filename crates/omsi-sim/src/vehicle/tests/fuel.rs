//! The fuel pump (`veh_tank`) as a script runs it: what the "full tank" start and the petrol
//! station both fill the tank with.

use super::*;

/// A bus whose script starts it with 15 % of a 250 l tank and whose pump puts 3 l in a
/// second, up to 250 (the SD202's way); `pump`: whether it has the pump at all.
fn bus(pump: bool) -> VehicleInstance {
    let trigger = if pump {
        "{trigger:veh_tank}\n(L.L.engine_tank_content) 3 (L.S.Timegap) * + 250 min (S.L.engine_tank_content)\n{end}\n"
    } else {
        ""
    };
    bus_with(
        &format!("{{init}}\n37.5 (S.L.engine_tank_content)\n{{end}}\n{trigger}"),
        "engine_tank_content\n",
    )
}

pub(super) fn bus_with(script_text: &str, varlist: &str) -> VehicleInstance {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "omsi_fuel_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("engine.osc");
    std::fs::write(&script, script_text).unwrap();
    let vars = dir.join("vars.txt");
    std::fs::write(&vars, varlist).unwrap();
    let program = omsi_script::compile(&omsi_script::CompileInput {
        scripts: vec![script],
        varlists: vec![vars],
        ..Default::default()
    });
    assert!(program.errors.is_empty(), "{:?}", program.errors);
    let ty = Arc::new(VehicleType {
        def: Default::default(),
        model: Model::default(),
        model_dir: dir.clone(),
        program: Arc::new(program),
        meshes: Vec::new(),
        lod_meshes: Vec::new(),
        paint_schemes: Vec::new(),
        texchanges: Vec::new(),
        wheel_meshes: Vec::new(),
        suspension_axles: Vec::new(),
        missing_packs: Vec::new(),
        mesh_bounds: Vec::new(),
        mesh_boxes: Vec::new(),
    });
    std::fs::remove_dir_all(dir).unwrap();
    VehicleInstance::new(ty, VehicleHost::new(Default::default()))
}

#[test]
fn the_pump_fills_the_tank_to_what_the_script_holds() {
    let mut v = bus(true);
    assert_eq!(v.var("engine_tank_content"), Some(37.5));
    // filled to the script's own top, and no further
    assert_eq!(v.refuel(), Some(250.0));
    assert_eq!(v.var("engine_tank_content"), Some(250.0));
    // a full tank stays full; the clock the script reads is left as it was
    let gap = v.host.clock.timegap;
    assert_eq!(v.refuel(), Some(250.0));
    assert_eq!(v.host.clock.timegap, gap);
}

/// An electric bus: its diesel tank (heating) is full from the start, and its pump charges
/// the battery 1 % a second. A full tank charges the battery too (#3784).
#[test]
fn the_pump_charges_a_battery_behind_a_full_tank() {
    let mut v = bus_with(
        "{init}\n250 (S.L.engine_tank_content)\n20 (S.L.batt_charge)\n{end}\n\
         {trigger:veh_tank}\n(L.L.engine_tank_content) 3 (L.S.Timegap) * + 250 min (S.L.engine_tank_content)\n\
         (L.L.batt_charge) 1 (L.S.Timegap) * + 100 min (S.L.batt_charge)\n{end}\n",
        "engine_tank_content\nbatt_charge\n",
    );
    assert_eq!(v.refuel(), Some(250.0));
    assert_eq!(v.var("batt_charge"), Some(100.0));
}

#[test]
fn a_bus_without_a_pump_keeps_its_tank() {
    let mut v = bus(false);
    assert_eq!(v.refuel(), None);
    assert_eq!(v.var("engine_tank_content"), Some(37.5));
}

#[test]
fn a_paint_scheme_name_with_a_leading_space_is_found() {
    let dir = std::env::temp_dir().join(format!("omsi_cti_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("a.cti"),
        "[item]\n White | Tector 7 | Manual\nbody\nx.png\n",
    )
    .unwrap();
    let schemes = crate::vehicle::types::load_paint_schemes(&dir);
    assert_eq!(
        schemes.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
        ["White | Tector 7 | Manual"]
    );
    let _ = std::fs::remove_dir_all(&dir);
}
