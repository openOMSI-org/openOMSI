//! Saved replays (#5346): written to the content folder's `Replays`, listed in the pause menu,
//! and shown again on the same map with the same bus. The traffic of the recording is put on
//! the road for as long as it is shown.

use super::*;
use hashbrown::HashMap;
use omsi_sim::replay::file::{self, Lacks};
use omsi_sim::replay::{Recorder, file_of};
use omsi_ui::i18n::tr_fill;
use std::path::{Path, PathBuf};

/// The recorded cars' ids here: above any the traffic or a LAN host gives.
const FIRST_ID: u64 = 1 << 48;
/// A replay further off than this waits for its key: the map there is still to be read (m).
const FAR: f64 = 300.0;

fn folder(app: &App) -> PathBuf {
    crate::startup::content_dir()
        .unwrap_or_else(|| app.args.root.clone())
        .join("Replays")
}

/// The saved replays, the newest first.
pub(crate) fn rows(app: &App) -> Vec<(String, String)> {
    let files = file::saved(&folder(app));
    if files.is_empty() {
        let unbound = app.settings.shortcuts.chord("replay").is_none();
        return vec![(empty_row(unbound), "back".into())];
    }
    (files.into_iter())
        .map(|(name, f)| (name, format!("replay {}", f.to_string_lossy())))
        .collect()
}

fn empty_row(unbound: bool) -> String {
    let text = if unbound {
        "No saved replays yet: bind Replay under Controls → Keyboard → App shortcuts to record"
    } else {
        "No saved replays yet"
    };
    omsi_ui::tr(text).into_owned()
}

impl App {
    fn replay_header(&self) -> Option<file::Header> {
        let p = self.player.as_ref()?;
        let d = &p.vehicle.ty.def;
        let map = self.world.as_ref()?.global.friendly_name.trim().to_string();
        Some(file::Header {
            version: option_env!("OPENOMSI_VERSION")
                .unwrap_or(env!("CARGO_PKG_VERSION"))
                .into(),
            map: self.args.map.replace('\\', "/"),
            map_name: map,
            bus: file_of(&p.vehicle),
            bus_name: format!("{} {}", d.manufacturer, d.type_name).trim().into(),
        })
    }

    /// The replay's S: the whole recording into a file with a name of its own.
    pub(super) fn save_replay(&mut self) {
        let Some(head) = self.replay_header() else {
            return;
        };
        let now = crate::real_time::now();
        let now = now.map(|n| (n.year as i64, n.month as u32, n.day as u32, n.secs as u32));
        let name = head.file_name(now);
        let out = folder(self).join(&name);
        let bus = self.player.as_ref().map(|p| &p.vehicle);
        let saved = bus.map_or(Ok(()), |v| self.cam.replay.recorder.save(&head, v, &out));
        let said = match saved {
            Ok(()) => {
                log::info!("replay saved: {}", out.display());
                tr_fill("Replay saved: {name}", &[("{name}", &name)])
            }
            Err(e) => {
                log::warn!("saving the replay {}: {e:#}", out.display());
                tr_fill("The replay could not be saved: {error}", &[("{error}", &e)])
            }
        };
        self.service_msg = Some((said, 5.0));
    }

    fn replay_lacks(&self, head: &file::Header) -> Option<Lacks> {
        let bus = file_of(&self.player.as_ref()?.vehicle);
        let there = |f: &str| omsi_lan::mirror::local_file(&self.args.root, f).is_some();
        head.lacks(&self.args.map, &bus, there)
    }

    /// A saved replay from the list.
    pub(crate) fn open_replay(&mut self, path: &Path) {
        if let Some(why) = self.no_replay() {
            self.service_msg = Some((omsi_ui::tr(why).into_owned(), 4.0));
            return;
        }
        let head = match file::open(path) {
            Ok(h) => h,
            Err(e) => return self.unreadable(path, "?", &e),
        };
        if let Some(why) = self.replay_lacks(&head) {
            let on_map = matches!(why, Lacks::Map | Lacks::OtherMap);
            let name = if on_map {
                &head.map_name
            } else {
                &head.bus_name
            };
            let name = [("{name}", name as &dyn std::fmt::Display)];
            let text = match why {
                Lacks::Map | Lacks::Bus => tr_fill("Not installed here: {name}", &name),
                Lacks::OtherMap => tr_fill(
                    "This replay was made on the map {name}: start a drive there first",
                    &name,
                ),
                Lacks::OtherBus => tr_fill(
                    "This replay needs the bus {name}: take it and open the replay again",
                    &name,
                ),
            };
            self.service_msg = Some((text, 8.0));
            return;
        }
        let Some(p) = self.player.as_ref() else {
            return;
        };
        let mut recorder = match Recorder::open(path, &p.vehicle) {
            Ok(r) => r,
            Err(e) => return self.unreadable(path, &head.version, &e),
        };
        let here = p.vehicle.position;
        let first = recorder.span().and_then(|s| recorder.at(s.0));
        let far = first.is_some_and(|v| (v.bus[0].position - here).length() > FAR);
        let (ids, missing) = self.put_replay_cars(&recorder);
        recorder.rename_cars(&ids);
        self.show_replay(Some((recorder, ids.into_values().collect())), !far);
        if !missing.is_empty() {
            let names = missing.join(", ");
            log::warn!("replay {}: not installed here: {names}", path.display());
            let text = tr_fill("Not installed here: {name}", &[("{name}", &names)]);
            self.service_msg = Some((text, 8.0));
        }
    }

    fn unreadable(&mut self, path: &Path, version: &str, e: &anyhow::Error) {
        log::warn!("replay {}: {e:#}", path.display());
        let text = tr_fill(
            "The replay cannot be read (saved by openOMSI {version})",
            &[("{version}", &version)],
        );
        self.service_msg = Some((text, 6.0));
    }

    /// The recording's cars put on the road: their ids here by those in the recording, and
    /// the vehicles this installation has not.
    fn put_replay_cars(&mut self, recorder: &Recorder) -> (HashMap<u64, u64>, Vec<String>) {
        let (mut ids, mut missing) = (HashMap::new(), Vec::new());
        let (Some(t), Some(w), Some(r), Some(scene)) = (
            self.session.traffic.as_mut(),
            self.world.as_ref(),
            self.renderer.as_ref(),
            self.scene.as_mut(),
        ) else {
            return (ids, missing);
        };
        let root = &self.args.root;
        let mut types = HashMap::new();
        for (id, car, at) in recorder.cars() {
            let ty = types.entry(car.file.clone()).or_insert_with(|| {
                let path = omsi_lan::mirror::local_file(root, &car.file)?;
                t.loaded_type(&path).or_else(|| {
                    let ty = omsi_sim::VehicleType::load_ai(root, &path);
                    ty.ok().map(std::sync::Arc::new)
                })
            });
            let Some(ty) = ty.clone() else {
                let name = car.file.rsplit('/').next().unwrap_or(&car.file).to_string();
                if !missing.contains(&name) {
                    missing.push(name);
                }
                continue;
            };
            let paints = &ty.paint_schemes;
            let scheme = paints
                .iter()
                .position(|p| p.name.trim().eq_ignore_ascii_case(&car.paint));
            let here = FIRST_ID + ids.len() as u64;
            let none = Default::default();
            t.add_mirror_car(w, here, ty, scheme, &none, None, at, 0.0, false);
            crate::view_sync::apply_traffic(t, &mut self.gfx.sim_view.traffic, w, r, scene);
            ids.insert(id, here);
        }
        (ids, missing)
    }

    /// The recording's cars off the road again.
    pub(super) fn take_replay_cars(&mut self, ids: &[u64]) {
        let Some(t) = self.session.traffic.as_mut() else {
            return;
        };
        t.sim.replayed_only = false;
        for &id in ids {
            t.remove_car(id);
        }
        if let (Some(w), Some(r), Some(scene)) = (
            self.world.as_ref(),
            self.renderer.as_ref(),
            self.scene.as_mut(),
        ) {
            crate::view_sync::apply_traffic(t, &mut self.gfx.sim_view.traffic, w, r, scene);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_replay_of_another_map_or_bus_is_not_shown() {
        let mut app = super::super::replay::tests::app_with_a_recording();
        app.args.map = "maps/M/global.cfg".into();
        let bus = file_of(&app.player.as_ref().unwrap().vehicle);
        let head = |map: &str, bus: &str| file::Header {
            map: map.into(),
            bus: bus.into(),
            ..Default::default()
        };
        let lacks = |map, bus| app.replay_lacks(&head(map, bus));
        assert_eq!(lacks("maps\\m\\global.cfg", &bus), None);
        assert_eq!(lacks("maps/None/global.cfg", &bus), Some(Lacks::Map));
        let other = "Vehicles/None/None.bus";
        assert_eq!(lacks("maps/M/global.cfg", other), Some(Lacks::Bus));
    }

    #[test]
    fn empty_row_tells_when_the_replay_shortcut_is_unbound() {
        assert_eq!(empty_row(false), "No saved replays yet");
        assert!(empty_row(true).contains("App shortcuts"));
    }

    #[test]
    fn a_saved_replay_plays_and_leaves_the_drives_own_recording() {
        let mut app = super::super::replay::tests::app_with_a_recording();
        let p = app.player.as_ref().unwrap();
        let mut file = Vec::new();
        let vars = file::var_names(&p.vehicle);
        let recorder = &app.cam.replay.recorder;
        recorder
            .write(&Default::default(), &vars, &mut file)
            .unwrap();
        let saved = Recorder::read(&file[..], &vars, &p.vehicle.state.vars).unwrap();
        app.cam.replay.recorder.clear();
        app.show_replay(Some((saved, Vec::new())), true);
        app.frame_replay();
        assert!(app.paused && app.menus.notices[0].text.contains("0:10"));
        app.replay_key(KeyCode::Escape, true, false);
        assert!(!app.paused && app.cam.replay.showing.is_none());
    }
}
