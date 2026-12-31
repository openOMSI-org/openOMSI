//! The AI vehicles' sounds: the view sync's side of the traffic that is heard.

use crate::traffic::Traffic;
use glam::DVec3;
use hashbrown::HashMap;
use parking_lot::Mutex;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};

/// A vehicle definition's `[sound_ai]` (else `[sound]`) configuration, the folder its clips
/// are named from, and those clips' files.
pub(crate) struct SoundPlan {
    cfg: Arc<omsi_vehicle::SoundCfg>,
    dir: std::path::PathBuf,
    clips: Vec<std::path::PathBuf>,
}

fn own_horn(cfg: &omsi_vehicle::SoundCfg) -> Option<&str> {
    cfg.sounds.iter().map(|s| s.file.trim()).find(|f| {
        let f = f.to_ascii_lowercase();
        f.contains("hupe") || f.contains("horn")
    })
}

/// Whether `horn` is one of OMSI 2's own AI horns (`Sounds/AI_Cars/hupe*.wav`).
fn stock_horn(horn: &std::path::Path) -> bool {
    horn.parent()
        .and_then(|d| d.file_name())
        .is_some_and(|d| d.eq_ignore_ascii_case("AI_Cars"))
}

pub(crate) type SoundCfgs =
    Arc<Mutex<HashMap<std::path::PathBuf, Option<Arc<omsi_vehicle::SoundCfg>>>>>;

fn sound_cfg(cfgs: &SoundCfgs, path: &std::path::Path) -> Option<Arc<omsi_vehicle::SoundCfg>> {
    if let Some(cfg) = cfgs.lock().get(path) {
        return cfg.clone();
    }
    let cfg = omsi_vehicle::SoundCfg::load(path)
        .map_err(|e| log::warn!("{e}"))
        .ok()
        .map(Arc::new);
    cfgs.lock()
        .entry(path.to_path_buf())
        .or_insert(cfg)
        .clone()
}

fn make_plan(cfgs: &SoundCfgs, dir: &std::path::Path, rel: &str) -> Option<Arc<SoundPlan>> {
    let path = omsi_cfg::resolve_path(dir, rel);
    let cfg = sound_cfg(cfgs, &path)?;
    let dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let clips = omsi_audio::SoundSet::clip_paths(&cfg, &dir);
    Some(Arc::new(SoundPlan { cfg, dir, clips }))
}

enum PlanState {
    Reading(Receiver<Option<Arc<SoundPlan>>>),
    /// (None: the definition names no sound, or its configuration does not load)
    Made(Option<Arc<SoundPlan>>),
}

/// What each vehicle definition (by its file) is heard with, read on a worker: a big bus
/// names hundreds of files, and looking them up in the frame stalled it (#5712).
#[derive(Default)]
pub(crate) struct SoundPlans(HashMap<std::path::PathBuf, PlanState>);

impl SoundPlans {
    /// `None` while the plan is being read; `wait`: read it here.
    fn get(
        &mut self,
        cfgs: &SoundCfgs,
        def: &omsi_vehicle::Vehicle,
        wait: bool,
    ) -> Option<Option<Arc<SoundPlan>>> {
        if !self.0.contains_key(def.path.as_path()) {
            self.0.insert(def.path.clone(), start_plan(cfgs, def, wait));
        }
        let state = self.0.get_mut(def.path.as_path())?;
        if let PlanState::Reading(rx) = state {
            match rx.try_recv() {
                Ok(plan) => *state = PlanState::Made(plan),
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => *state = PlanState::Made(None),
            }
        }
        match state {
            PlanState::Made(plan) => Some(plan.clone()),
            PlanState::Reading(_) => None,
        }
    }
}

fn start_plan(cfgs: &SoundCfgs, def: &omsi_vehicle::Vehicle, wait: bool) -> PlanState {
    let Some(rel) = def.sound_ai.as_ref().or(def.sound.as_ref()) else {
        return PlanState::Made(None);
    };
    if !wait {
        let (tx, rx) = std::sync::mpsc::channel();
        let (cfgs, dir, rel) = (cfgs.clone(), def.dir().to_path_buf(), rel.to_string());
        let started = std::thread::Builder::new()
            .name("sound plan".into())
            .spawn(move || {
                let _ = tx.send(make_plan(&cfgs, &dir, &rel));
            });
        if started.is_ok() {
            return PlanState::Reading(rx);
        }
    }
    PlanState::Made(make_plan(cfgs, def.dir(), rel))
}

impl Traffic {
    pub(crate) fn has_sound_set(&self, id: u64) -> bool {
        self.sounds.contains_key(&id) || self.riding_sounds.as_ref().is_some_and(|r| r.0 == id)
    }

    /// Play the `[sound_ai]` sets of the cars near `listener` (others are silenced).
    /// `street_cond` is the state of the road (see `VehicleHost::street_cond`): the stock
    /// AI sound configuration fades `WetLane_1`/`WetLane_2` in with it, which is what a car
    /// driving past through the wet sounds like. `muffled`: the listener (the player) sits in
    /// a cabin right now, so every AI car's sound is heard through that bodywork and glass -
    /// a passing car's horn does not simply sound like the street outside once the windows
    /// are shut. `riding`: the AI bus the player rides in on foot - heard from inside it.
    /// `volume`: the traffic's volume (OMSI's `sound_ai`).
    pub fn update_audio(
        &mut self,
        audio: &omsi_audio::AudioEngine,
        listener: DVec3,
        street_cond: f32,
        muffled: bool,
        riding: Option<u64>,
        volume: f32,
    ) {
        self.update_riding_audio(audio, riding, volume);
        let freed = audio.trim_clips(std::time::Duration::from_secs(60));
        if freed > 0 && omsi_cfg::flags::OMSI_PROFILE.is_set() {
            log::info!(
                "sound clips: {:.1} MB nobody used for a minute let go",
                freed as f64 / 1e6
            );
        }
        for mut s in self.orphan_sounds.drain(..) {
            s.stop_all(audio);
        }
        let near = 250.0;
        // what the sounds read of the cars, taken from the traffic (`SoundFrame`)
        let mut frame = std::mem::take(&mut self.sound_frame);
        self.sim
            .snapshot_sounds(&mut frame, listener, near * 1.2, street_cond, riding);
        let mut triggers = Vec::new();
        for c in frame.cars() {
            // (the bus ridden in is heard from inside, by `update_riding_audio`)
            if !c.heard {
                if let Some(mut s) = self.sounds.remove(&c.id) {
                    s.stop_all(audio);
                }
                continue;
            }
            let d = (c.position - listener).length();
            if !self.sounds.contains_key(&c.id) && d < near {
                let wait = audio.is_capture();
                let plan = self.sound_plans.get(&self.sound_cfgs, &c.ty.def, wait);
                if let Some(Some(plan)) = plan {
                    // an articulated bus's rear section sounds too (its engine, on a pusher)
                    let mut parts = Vec::new();
                    let mut read = true;
                    for (i, t) in c.part_types.iter().enumerate() {
                        match self.sound_plans.get(&self.sound_cfgs, &t.def, wait) {
                            Some(Some(part)) => parts.push((i, part)),
                            Some(None) => {}
                            None => read = false,
                        }
                    }
                    // the clips are read in the background the first time; silent till then
                    let ready = read
                        && audio.clips_ready(&plan.clips)
                        && parts.iter().all(|(_, part)| audio.clips_ready(&part.clips));
                    if ready {
                        let number = &c.number;
                        let mut ss = omsi_audio::SoundSet::new_exterior(
                            audio,
                            &plan.cfg.chosen_for(number),
                            &plan.dir,
                        );
                        ss.master = volume;
                        for (i, part) in &parts {
                            ss.add_part(
                                *i,
                                omsi_audio::SoundSet::new_exterior(
                                    audio,
                                    &part.cfg.chosen_for(number),
                                    &part.dir,
                                ),
                            );
                        }
                        triggers.push((c.id, ss.curve_triggers().into_iter().collect()));
                        self.sounds.insert(c.id, ss);
                    }
                }
            }
            if let Some(ss) = self.sounds.get_mut(&c.id) {
                ss.set_muffled(muffled);
                let xf = c.world;
                let vars = frame.vars(c);
                let var = |n: &str| c.var_slot(n).and_then(|i| vars.get(i).copied());
                let at_fire = |t: &str, n: &str| -> Option<f32> {
                    let vals = &c
                        .fired_vars
                        .iter()
                        .rev()
                        .find(|(k, _)| k.eq_ignore_ascii_case(t))?
                        .1;
                    c.var_slot(n).and_then(|i| vals.get(i).copied())
                };
                ss.update_fired(audio, &var, &xf, &c.fired, &at_fire);
                let parts = frame.parts(c);
                ss.update_parts(audio, &var, &|i| parts.get(i).copied(), &c.fired, &at_fire);
                for (t, f) in &c.fired_files {
                    ss.play_file_trigger(audio, t, f, &var, &xf);
                }
            }
        }
        // (a new sound set tells its car which triggers to keep the variables of)
        for (id, t) in triggers {
            self.sim.set_sound_triggers(id, t);
        }
        self.play_horns(audio, &frame, listener, muffled, volume);
        self.sound_frame = frame;
    }

    /// The horns of the cars that honked (`TrafficSim::honked`, in the `SoundFrame`): a car
    /// whose own sound set answers `ev_AI_Horn` was heard by it already; every other one
    /// sounds the horn its mod gave it, or one of the game's own recordings (the stock horns of
    /// `Sounds/AI_Cars` sound like a synthesizer), where it stands.
    fn play_horns(
        &mut self,
        audio: &omsi_audio::AudioEngine,
        frame: &omsi_sim::view_events::SoundFrame,
        listener: DVec3,
        muffled: bool,
        volume: f32,
    ) {
        for (id, heavy, position, ty) in &frame.honks {
            if (*position - listener).length() > 250.0 {
                continue;
            }
            let plan = self
                .sound_plans
                .get(&self.sound_cfgs, &ty.def, audio.is_capture())
                .flatten();
            if plan.as_ref().is_some_and(|p| {
                p.cfg.sounds.iter().any(|s| {
                    s.triggers
                        .iter()
                        .any(|t| t.trim().eq_ignore_ascii_case("ev_AI_Horn"))
                })
            }) {
                continue;
            }
            let clip = plan
                .as_ref()
                .and_then(|p| own_horn(&p.cfg).map(|f| omsi_cfg::resolve_path(&p.dir, f)))
                .filter(|p| !stock_horn(p) && omsi_cfg::vfs::is_file(p))
                .and_then(|p| audio.load_clip(&p))
                .unwrap_or_else(|| omsi_audio::recorded::horn(*heavy, *id));
            let at = *position + DVec3::Z * 0.8;
            audio.play(
                clip,
                omsi_audio::mixer::VoiceParams {
                    gain: volume,
                    pitch: 1.0,
                    looping: false,
                    position: Some(at.as_vec3()),
                    doppler: true,
                    range: 15.0,
                    lowpass_hz: if muffled { 1500.0 } else { 0.0 },
                    important: false,
                    indoors: false,
                    aboard: 0.0,
                },
            );
        }
    }

    /// The AI bus ridden in on foot: its full `[sound]` set from inside ([viewpoint] 2, the
    /// outside sounds through what it has open - its own `Snd_OutsideVol`), instead of its
    /// `[sound_ai]` heard as from the street (#1286: a passenger heard next to nothing).
    fn update_riding_audio(
        &mut self,
        audio: &omsi_audio::AudioEngine,
        riding: Option<u64>,
        volume: f32,
    ) {
        if self.riding_sounds.as_ref().map(|r| r.0) != riding {
            if let Some((_, mut s)) = self.riding_sounds.take() {
                s.stop_all(audio);
            }
        }
        let Some(id) = riding else { return };
        let Some(c) = self.sim.cars.iter_mut().find(|c| c.id == id) else {
            if let Some((_, mut s)) = self.riding_sounds.take() {
                s.stop_all(audio);
            }
            return;
        };
        if let Some(mut s) = self.sounds.remove(&id) {
            s.stop_all(audio);
        }
        if self.riding_sounds.is_none() {
            let cfgs = &self.sound_cfgs;
            let load = |def: &omsi_vehicle::Vehicle| {
                let rel = def.sound.clone().or_else(|| def.sound_ai.clone())?;
                let path = omsi_cfg::resolve_path(def.dir(), &rel);
                let cfg = sound_cfg(cfgs, &path)?;
                Some((
                    cfg,
                    path.parent().map(|p| p.to_path_buf()).unwrap_or_default(),
                ))
            };
            let Some((cfg, dir)) = load(&c.vehicle.ty.def) else {
                return;
            };
            let parts: Vec<_> = c
                .vehicle
                .trailers
                .iter()
                .enumerate()
                .filter_map(|(i, t)| load(&t.ty.def).map(|p| (i, p)))
                .collect();
            if !audio.clips_ready(&omsi_audio::SoundSet::clip_paths(&cfg, &dir))
                || !parts
                    .iter()
                    .all(|(_, (c, d))| audio.clips_ready(&omsi_audio::SoundSet::clip_paths(c, d)))
            {
                return;
            }
            let number = c.vehicle.number();
            let mut ss = omsi_audio::SoundSet::new(audio, &cfg.chosen_for(&number), &dir);
            ss.master = volume;
            for (i, (pc, pd)) in &parts {
                ss.add_part(
                    *i,
                    omsi_audio::SoundSet::new(audio, &pc.chosen_for(&number), pd),
                );
            }
            ss.set_doors(&omsi_sim::people::cabin::door_points(&c.vehicle));
            self.riding_sounds = Some((id, ss));
        }
        if let Some((_, ss)) = self.riding_sounds.as_mut() {
            let fired = std::mem::take(&mut c.vehicle.host.fired_triggers);
            let fired_vars = std::mem::take(&mut c.vehicle.host.fired_trigger_vars);
            let fired_files = std::mem::take(&mut c.vehicle.host.fired_file_triggers);
            let v = &c.vehicle;
            ss.set_inside(true);
            ss.set_muffled(true);
            ss.set_listener_vehicle(true);
            // (how open this bus is to the street, for its own outside sounds and the traffic's)
            omsi_audio::soundset::set_outside_open(Some(v.var("Snd_OutsideVol").unwrap_or(0.0)));
            let xf = v.world_transform();
            let at_fire = |t: &str, n: &str| -> Option<f32> {
                let vals = &fired_vars
                    .iter()
                    .rev()
                    .find(|(k, _)| k.eq_ignore_ascii_case(t))?
                    .1;
                v.var_slot(n).and_then(|i| vals.get(i).copied())
            };
            ss.update_fired(audio, &|n| v.var(n), &xf, &fired, &at_fire);
            ss.update_parts(
                audio,
                &|n| v.var(n),
                &|i| v.trailers.get(i).map(|t| t.world_transform()),
                &fired,
                &at_fire,
            );
            for (t, f) in &fired_files {
                ss.play_file_trigger(audio, t, f, &|n| v.var(n), &xf);
            }
        }
    }
}

#[cfg(test)]
mod horn_tests {
    #[test]
    fn an_ai_bus_honks_with_the_horn_of_its_own_sound_set() {
        let dir = std::env::temp_dir().join(format!("openomsi_horn_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = dir.join("sound_AI.cfg");
        std::fs::write(&cfg, "[sound]\nengine.wav\n1\n\n[sound]\nSD_hupe_lang.wav\n1\n\n[volcurve]\ncockpit_hupe_volume\n").unwrap();
        let loaded = omsi_vehicle::SoundCfg::load(&cfg).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(super::own_horn(&loaded), Some("SD_hupe_lang.wav"));
    }

    #[test]
    fn only_the_horns_of_omsi_2_itself_are_replaced() {
        let stock = |p: &str| super::stock_horn(std::path::Path::new(p));
        assert!(stock("omsi/Sounds/AI_Cars/hupe.wav"));
        assert!(stock("omsi/sounds/ai_cars/Hupe_Lkw.wav"));
        assert!(!stock("omsi/Vehicles/MAN_SD202/Sound/SD_hupe_lang.wav"));
    }
}

#[cfg(test)]
mod plan_tests {
    use super::{SoundCfgs, SoundPlans};

    #[test]
    fn a_vehicles_sounds_are_looked_up_off_the_frame() {
        let dir = std::env::temp_dir().join(format!("openomsi_plan_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("sound_AI.cfg"), "[sound]\nengine.wav\n1\n").unwrap();
        let def = |file: &str, sound: Option<&str>| omsi_vehicle::Vehicle {
            path: dir.join(file),
            sound_ai: sound.map(Into::into),
            ..Default::default()
        };
        let (bus, silent) = (def("a.bus", Some("sound_AI.cfg")), def("b.bus", None));
        let (cfgs, mut plans) = (SoundCfgs::default(), SoundPlans::default());

        assert!(plans.get(&cfgs, &silent, false).unwrap().is_none());
        assert!(plans.get(&cfgs, &bus, true).unwrap().is_some());

        let mut plans = SoundPlans::default();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let plan = loop {
            if let Some(plan) = plans.get(&cfgs, &bus, false) {
                break plan;
            }
            assert!(std::time::Instant::now() < until);
            std::thread::sleep(std::time::Duration::from_millis(2));
        };
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(plan.unwrap().clips, [dir.join("engine.wav")]);
    }
}
