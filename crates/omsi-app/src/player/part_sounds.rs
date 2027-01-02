//! The sounds of the own train's coupled parts, each at its place.

use omsi_audio::{AudioEngine, SoundSet};

/// The fitted devices come from here on among the parts of a sound set.
const DEVICES: usize = 1 << 16;

/// The `[sound]`s of the devices fitted into the bus.
pub(super) fn add_devices(
    a: &AudioEngine,
    ss: &mut SoundSet,
    bus: &omsi_vehicle::Vehicle,
    number: &str,
) {
    for d in &bus.devices {
        let Some(rel) = &d.def.sound else { continue };
        let path = omsi_cfg::resolve_path(d.def.dir(), rel);
        match omsi_vehicle::SoundCfg::load(&path) {
            Ok(cfg) => {
                let dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
                let set = SoundSet::new(a, &cfg.chosen_for(number), &dir);
                ss.add_part(DEVICES + d.number, set);
            }
            Err(e) => log::warn!("{e}"),
        }
    }
}

pub(super) fn play_devices(
    a: &AudioEngine,
    ss: &mut SoundSet,
    v: &omsi_sim::VehicleInstance,
    fired: &[String],
    files: &[(String, String)],
    at_fire: &dyn Fn(&str, &str) -> Option<f32>,
) {
    let origin = omsi_audio::place::origin();
    for (i, part) in ss.parts.iter_mut().filter(|(i, _)| *i >= DEVICES) {
        let xf = v.device_transform(*i - DEVICES, origin);
        part.update_fired(a, &|n| v.var(n), &xf, fired, at_fire);
        for (trigger, file) in files {
            part.play_file_trigger(a, trigger, file, &|n| v.var(n), &xf);
        }
    }
}

/// What the parts' own scripts fired (`VehicleInstance::take_part_fired`).
pub(super) type PartFired = (Vec<Option<Vec<String>>>, Vec<Vec<(String, String)>>);

/// Each coupled part's sounds at its place: a part that runs its own scripts (the NF6D's rear
/// cab car) by its own variables and what they fired, the others by the leading vehicle's
/// (`fired`, `at_fire`).
pub(super) fn play(
    a: &AudioEngine,
    ss: &mut SoundSet,
    v: &omsi_sim::VehicleInstance,
    own: &PartFired,
    fired: &[String],
    at_fire: &dyn Fn(&str, &str) -> Option<f32>,
) {
    for (i, part) in ss.parts.iter_mut().filter(|(i, _)| *i < DEVICES) {
        let Some(t) = v.trailers.get(*i) else {
            part.stop_all(a);
            continue;
        };
        let pxf = t.transform_from(omsi_audio::place::origin());
        let var = |n: &str| t.run_var(n).or_else(|| v.var(n));
        match own.0.get(*i).and_then(|f| f.as_ref()) {
            Some(mine) => part.update_fired(a, &var, &pxf, mine, &|_, _| None),
            None => part.update_fired(a, &|n| v.var(n), &pxf, fired, at_fire),
        }
        for (trigger, file) in own.1.get(*i).into_iter().flatten() {
            part.play_file_trigger(a, trigger, file, &var, &pxf);
        }
    }
}
