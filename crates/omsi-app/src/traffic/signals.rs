//! The blue lights and the siren of the police cars on a call (`omsi_sim::ai_traffic::police`).

use super::*;

#[derive(Default)]
pub(crate) struct Signals {
    /// Where the last picture was seen from.
    pub(crate) eye: DVec3,
    beacons: omsi_scene::beacons::Beacons,
    sirens: omsi_audio::siren::Sirens,
}

/// After `lights::collect`.
pub(crate) fn blue_lights(
    t: Option<&mut Traffic>,
    scene: &mut omsi_render::Scene,
    cam: &omsi_render::Camera,
    night: f32,
) {
    let Some(t) = t else { return };
    t.signals.eye = cam.position;
    let sim = &t.sim;
    let cars = (sim.police.on_duty())
        .filter_map(|(id, _)| Some((id, &sim.cars.iter().find(|c| c.id == id)?.vehicle)));
    let (coronas, lights) = (&mut scene.coronas, &mut scene.lights);
    (t.signals.beacons).push(coronas, lights, cars, sim.time, night);
}

impl Traffic {
    /// The horn of each police car driving to an accident that does not sound one of its own.
    pub(crate) fn update_sirens(
        &mut self,
        audio: &omsi_audio::AudioEngine,
        muffled: bool,
        volume: f32,
    ) {
        let mut cars = Vec::new();
        for (id, _) in self.sim.police.on_duty().filter(|c| c.1) {
            let Some(c) = self.sim.cars.iter().find(|c| c.id == id) else {
                continue;
            };
            let v = &c.vehicle;
            let silent = match self.sounds.get(&id) {
                Some(s) => !s.has_siren(&|n| v.var(n).is_some()),
                // (not read yet, unless it has no sounds at all)
                None => v.ty.def.sound_ai.is_none() && v.ty.def.sound.is_none(),
            };
            if silent {
                cars.push((id, (v.position + DVec3::Z * 1.5).as_vec3()));
            }
        }
        if !cars.is_empty() || !self.signals.sirens.is_silent() {
            let now = self.sim.time;
            (self.signals.sirens).update(audio, &cars, now, muffled, volume);
        }
    }
}
