//! The end of a session and the situations saved: the quicksave, the save slots, the last
//! situation, and the restart after the graphics device was lost.

use super::*;

impl App {
    /// Save the personnel file and the session summary (once: every caller ends the game,
    /// and the frames the loop still runs before it stops count no more time).
    pub(crate) fn finish_session(&mut self) {
        crate::game_lists::flush_settings(true);
        self.write_session_log(true);
        self.save_drive();
        if !std::mem::replace(&mut self.exiting, true) {
            omsi_cfg::writes_done();
            // (what follows - plugins, the driver, the network - can hang or crash)
            omsi_platform::diagnostics::ended(
                "clean",
                Some(crate::support_bundle::diagnostics(self)),
            );
            log::info!("everything is saved, the game ends");
        }
        // Free-drive diagnostics also need the GPU summary when the player quits
        // normally. The existing timed-run report alone required --exit-after.
        // Print already collected timestamps; shutdown adds no profiling work or fence.
        if !self.perf.gpu_reported && omsi_cfg::flags::OMSI_GPU_TIMERS.is_set() {
            self.perf.gpu_reported = true;
            if let Some(renderer) = self.renderer.as_ref() {
                for (pass, ms, frames) in renderer.gpu_pass_times() {
                    log::info!("session gpu pass {pass}: {ms:.2} ms ({frames} views measured)");
                }
                let frames = self.perf.total_frames.max(1) as f64;
                for (key, count) in renderer.counts.borrow().iter() {
                    log::info!("session draw count {key}: {:.1} per frame", count / frames);
                }
            }
        }
        // (the tiles loaded on the way added to what the map lacks)
        if let Some(w) = self.world.clone() {
            let mut none = None;
            crate::app::report_missing_content(&w, &mut none);
        }
        // PluginFinalize, as OMSI calls it on the way out
        if let Some(mut p) = self.integrations.plugins.take() {
            p.finalize();
        }
    }

    fn save_drive(&mut self) {
        // (without a bus now - the AI drives it, or it was removed - what was driven counts)
        if self.session.career.seconds <= 0.0 {
            return;
        }
        // the situation to continue next time (OMSI writes it when a map is left; once, as
        // the rest: `career.seconds` is zero after the first time)
        self.settle_depot_switch(true);
        self.save_last_situation();
        self.save_career();
        self.save_session();
        self.record_depot_bus();
        self.session.career.seconds = 0.0;
    }

    /// The session summary so far; the drive can go on after it.
    pub(crate) fn save_session(&mut self) {
        self.write_session(omsi_career::career::Write::Now);
    }

    fn write_session(&mut self, when: omsi_career::career::Write) {
        if self.session.career.seconds <= 0.0 {
            return;
        }
        let bus = self.args.bus.clone().unwrap_or_default();
        if let Err(e) = self.session.career.write_session(
            &self.args.map,
            &bus,
            self.args.line.as_deref(),
            self.args.tour.as_deref(),
            when,
        ) {
            log::warn!("writing the session summary: {e}");
        }
    }

    pub(crate) fn quicksave_file(&self) -> Option<PathBuf> {
        let file = crate::startup::content_dir()
            .unwrap_or_else(|| self.args.root.clone())
            .join("Situations")
            .join("quicksave.osn");
        newer_quicksave(
            file,
            crate::startup::save_fallback_dir().map(|f| f.join("Situations").join("quicksave.osn")),
        )
    }

    /// (with the plugin command on, `omsi.command('load')` loads the quicksave at once, as it
    /// did before the list)
    pub(crate) fn choose_load(&mut self, quicksave: Option<PathBuf>) {
        if !self.integrations.plugin_command {
            return self.open_list(crate::game_lists::ListKind::LoadSaves);
        }
        self.close_game_menu();
        match quicksave {
            Some(file) => self.menus.load_request = Some(file),
            None => self.service_msg = Some(("No quicksave yet (Ctrl+S saves one)".into(), 4.0)),
        }
    }

    /// A fresh process, as OMSI loads a situation into a fresh world: the caller ends this
    /// session.
    pub(crate) fn load_situation_file(&mut self, file: &Path) -> bool {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let mut cmd = std::process::Command::new(exe);
        cmd.arg("--root")
            .arg(&self.args.root)
            .arg("--no-menu")
            .arg("--situation")
            .arg(&file);
        self.pass_session_args(&mut cmd);
        // (the duty typed by itself goes on being typed: `--autostart` with a situation)
        if self.player.as_ref().is_some_and(|p| p.duty_typed) {
            cmd.arg("--autostart");
        }
        match cmd.spawn() {
            Ok(_) => {
                log::info!("loading {} in a new game", file.display());
                true
            }
            Err(e) => {
                self.service_msg = Some((format!("Could not start the game again ({e})"), 5.0));
                false
            }
        }
    }

    /// OMSI's autosave of the last situation, as often as the setting says.
    pub(crate) fn autosave_when_due(&mut self) {
        let Some(p) = self.player.as_ref().filter(|_| !self.paused) else {
            return;
        };
        let kmh = p.vehicle.physics.velocity_kmh().abs();
        let last = &mut self.session.autosave;
        last.drove |= kmh > 5.0;
        let stopped = last.drove && kmh < 0.1;
        if kmh < 0.1 {
            // (a crash later on does not lose the trips driven, nor what a company's bus went through)
            if std::mem::take(&mut self.session.career.trip_unsaved) {
                self.write_session(omsi_career::career::Write::Later);
            }
            self.keep_lent_bus();
        }
        let last = &mut self.session.autosave;
        let since = self.clock.run_time - last.at;
        if autosave_due(&self.settings.autosave, since, stopped) {
            *last = Autosave {
                at: self.clock.run_time,
                drove: false,
            };
            self.autosave_last_situation();
            self.save_career();
            if self.session.career.must_write() {
                self.save_session();
            }
        }
    }

    /// Before the system ends the game for want of memory. (Also what is queued: it may not be
    /// on the disk yet when that happens.)
    pub(crate) fn save_while_memory_lasts(&mut self) {
        self.autosave_last_situation();
        self.save_career();
        self.save_session();
        self.keep_lent_bus();
    }

    pub(crate) fn keep_lent_bus(&mut self) {
        let lent = |id: &&str| omsi_shared_company::game::is_lent(id);
        let Some(id) = self.args.depot.as_deref().filter(lent) else {
            return;
        };
        let mut outing = crate::depot_bus::outing_since(
            &self.session.career,
            &self.args,
            &self.session.depot_base,
        );
        if outing.seconds < 60.0 || outing.metres < 1.0 {
            return;
        }
        let Some(wear) = self
            .player
            .as_ref()
            .map(|p| crate::depot_bus::wear(&p.vehicle))
        else {
            return;
        };
        let id = id.to_string();
        if outing.began == 0 {
            outing.began = omsi_launcher_lib::install::now_secs();
        }
        self.session.depot_base = crate::depot_bus::base_now(&self.session.career);
        self.session.depot_base.began = outing.began;
        self.session
            .depot_ids
            .keep(move || crate::depot_bus::record_wear(&id, &outing, wear));
    }

    /// The personnel file so far (each save adds only what is new since the last).
    pub(crate) fn save_career(&mut self) {
        if let Err(e) = self.session.career.save() {
            log::warn!("writing the personnel file: {e}");
        }
    }

    /// `laststn.osn` in the map's folder (the content folder's copy: the original is never
    /// written), as OMSI keeps it: the launcher offers to continue it. Not
    /// in a tutorial, a LAN session or without a bus of one's own.
    fn last_situation(&self) -> Option<LastSituation> {
        if self.menus.tutorial.is_some() || self.net.lan.is_some() {
            return None;
        }
        let (p, w, cam) = (
            self.player.as_ref()?,
            self.world.as_ref()?,
            self.camera.as_ref()?,
        );
        let map = self.args.map.replace('\\', "/");
        let rel = Path::new(&map).parent()?.join("laststn.osn");
        Some(LastSituation {
            out: crate::startup::content_dir()?.join(&rel),
            rel,
            sit: build_situation(
                &self.args,
                w,
                &self.clock,
                self.args.weather.as_deref(),
                Some(p),
                &self.placed_to_save(),
                cam,
                self.session.duty.as_ref(),
                "Last situation",
            ),
            textures: (crate::situation::saved_script_textures(&p.vehicle).iter())
                .map(|st| (st.rgba.clone(), st.width, st.height))
                .collect(),
            journey: self.session.journey.as_ref().map(|j| j.saved_text()),
        })
    }

    /// [`App::save_last_situation`] during the drive: the situation is put together
    /// now, the files (the situation, the script textures as PNG) are written on a thread of
    /// their own - on the frame's thread they made a hitch every five minutes.
    fn autosave_last_situation(&self) {
        let Some(last) = self.last_situation() else {
            return;
        };
        let spawned = std::thread::Builder::new()
            .name("autosave".into())
            .spawn(move || last.write());
        if let Err(e) = spawned {
            log::warn!("autosave: no thread to write it on: {e}");
        }
    }

    pub(crate) fn save_last_situation(&mut self) -> Option<PathBuf> {
        self.last_situation()?.write()
    }

    fn pass_session_args(&self, cmd: &mut std::process::Command) {
        if self.args.no_plugins {
            cmd.arg("--no-plugins");
        }
        cmd.arg("--traffic").arg(self.args.traffic.to_string());
        if self.args.passengers {
            cmd.arg("--passengers");
        }
        if self.args.no_timetable_buses {
            cmd.arg("--no-timetable-buses");
        }
        if let Some(d) = &self.args.driver {
            cmd.arg("--driver").arg(d);
        }
        if let Some(shift) = &self.args.shift {
            cmd.arg("--shift").arg(shift);
        }
    }

    /// The graphics device was lost (the driver reset the card: it ran out of memory, or a
    /// frame took it too long): the game starts again by itself on the situation just
    /// saved, with lighter graphics (`Settings::apply_safe_gpu`), and on Windows with the
    /// other graphics interface when the lost one was Vulkan. Twice at most in a row. False
    /// when it cannot (a LAN session, the tutorial, nothing to save): the session ends.
    pub(crate) fn restart_after_device_loss(&mut self) -> bool {
        if cfg!(windows)
            && self
                .renderer
                .as_ref()
                .is_some_and(|r| r.adapter_name.contains("(Vulkan)"))
        {
            crate::startup::mark_vulkan_lost();
        }
        let n = omsi_cfg::flags::OMSI_SAFE_GPU.parse::<u32>().unwrap_or(0);
        if n >= 2 {
            return false;
        }
        self.settle_depot_switch(true);
        let Some(file) = self.save_last_situation() else {
            return false;
        };
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let mut cmd = std::process::Command::new(exe);
        cmd.arg("--root")
            .arg(&self.args.root)
            .arg("--no-menu")
            .arg("--situation")
            .arg(&file);
        self.pass_session_args(&mut cmd);
        // (the duty typed by itself goes on being typed: `--autostart` with a situation)
        if self.player.as_ref().is_some_and(|p| p.duty_typed) {
            cmd.arg("--autostart");
        }
        if let Some(d) = &self.args.depot {
            cmd.arg("--depot").arg(d);
        }
        cmd.env("OMSI_SAFE_GPU", (n + 1).to_string());
        // (on Windows the other interface: DirectX 12 after Vulkan, Vulkan after DirectX 12 -
        // an AMD Radeon's DX12 driver lost the device where its Vulkan one did not, #274)
        let name = self
            .renderer
            .as_ref()
            .map(|r| r.adapter_name.clone())
            .unwrap_or_default();
        if cfg!(windows) {
            if name.contains("(Vulkan)") {
                cmd.env("OMSI_BACKEND", "dx12");
            } else if name.contains("(Dx12)") {
                cmd.env("OMSI_BACKEND", "vulkan");
            }
        }
        match cmd.spawn() {
            Ok(_) => {
                log::warn!(
                    "starting again with safer graphics on {} (the graphics device was lost)",
                    file.display()
                );
                true
            }
            Err(e) => {
                log::warn!("could not start the game again: {e}");
                false
            }
        }
    }

    /// Quick save: `Situations/quicksave.osn` next to the game, as OMSI's `quicksave`.
    pub(crate) fn quick_save(&mut self) {
        let (Some(w), Some(cam)) = (self.world.as_ref(), self.camera.as_ref()) else {
            return;
        };
        // into openOMSI's content folder, never the original installation (the menu and
        // --situation find it there as they find a mod's files)
        let dir = crate::startup::content_dir()
            .unwrap_or_else(|| self.args.root.clone())
            .join("Situations");
        let out = dir.join("quicksave.osn");
        let sit = build_situation(
            &self.args,
            w,
            &self.clock,
            self.args.weather.as_deref(),
            self.player.as_ref(),
            &self.placed_to_save(),
            cam,
            self.session.duty.as_ref(),
            "Quicksave",
        );
        match save_or_fallback(
            &sit,
            &out,
            Path::new("Situations").join("quicksave.osn").as_path(),
        ) {
            Ok(out) => {
                let journey = self.session.journey.as_ref().map(|j| j.saved_text());
                crate::journey::save_beside(&out, journey.as_deref());
                match self.player.as_ref() {
                    Some(p) => crate::situation::save_script_textures(&out, &p.vehicle),
                    None => {
                        crate::situation::write_script_textures(&out, &[] as &[(&[u8], u32, u32)])
                    }
                }
                log::info!(
                    "saved situation {} ({} vehicles)",
                    out.display(),
                    sit.vehicles.len()
                );
                self.service_msg = Some((
                    "Situation saved (quicksave): the launcher continues from it".into(),
                    4.0,
                ));
            }
            Err(e) => {
                log::warn!("saving {}: {e}", out.display());
                self.service_msg = Some((format!("Could not save ({e})"), 5.0));
            }
        }
    }

    /// The map's save slots, the newest first (as the launcher lists them to continue from).
    pub(crate) fn save_slots(&self) -> Vec<omsi_launcher_lib::SavedSituation> {
        omsi_launcher_lib::saved_situations(&self.args.map)
            .into_iter()
            .filter(|s| {
                s.file
                    .parent()
                    .and_then(|d| d.file_name())
                    .is_some_and(|d| d.eq_ignore_ascii_case(SAVES))
            })
            .collect()
    }

    /// A save of its own (#341): the situation into the next free `Saves/Slot <n>.osn` of
    /// the map's folder in the content folder, or with `over` into that slot of the map,
    /// which it replaces (#2556). The launcher offers them, with the last situation, to
    /// continue from.
    /// (`typed` is kept when the slot is saved over later, as a name given in the launcher is)
    pub(crate) fn save_slot_to(&mut self, over: Option<std::path::PathBuf>, typed: Option<String>) {
        let (Some(w), Some(cam)) = (self.world.as_ref(), self.camera.as_ref()) else {
            return;
        };
        let Some(dir) = crate::startup::content_dir().and_then(|base| {
            std::path::Path::new(&self.args.map.replace('\\', "/"))
                .parent()
                .map(|d| base.join(d).join(SAVES))
        }) else {
            return;
        };
        let _ = std::fs::create_dir_all(&dir);
        // (the slots of the fallback folder count too: a number is never given twice)
        let rel_dir = std::path::Path::new(&self.args.map.replace('\\', "/"))
            .parent()
            .map(|d| d.join(SAVES))
            .unwrap_or_default();
        let fallback = crate::startup::save_fallback_dir().map(|f| f.join(&rel_dir));
        // (only one of this map's own slots is ever written over, never an original OMSI 2
        // save, which is listed to load only)
        let over = over.and_then(|f| {
            self.save_slots()
                .into_iter()
                .find(|s| s.file == f && s.editable)
        });
        let Some((n, out, named)) = slot_target(&dir, fallback.as_deref(), over, typed) else {
            return;
        };
        let bus = self.player.as_ref().map(|p| {
            let d = &p.vehicle.ty.def;
            if d.type_name.trim().is_empty() {
                d.path
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default()
            } else {
                d.type_name.trim().to_string()
            }
        });
        let t = self.clock.time;
        let what = match (bus, self.session.duty.as_ref()) {
            (Some(b), Some(d)) => format!("{b}, line {} / {}", d.line.trim(), d.tour.trim()),
            (Some(b), None) => b,
            (None, _) => "on foot".to_string(),
        };
        let head = if out.file_stem().is_some_and(|s| s.to_string_lossy() == n) {
            n.clone()
        } else {
            format!("Slot {n}")
        };
        let name = named.clone().unwrap_or_else(|| {
            format!(
                "{head}: {what}, {:02}:{:02}",
                (t / 3600.0) as i32 % 24,
                ((t % 3600.0) / 60.0) as i32
            )
        });
        let mut sit = build_situation(
            &self.args,
            w,
            &self.clock,
            self.args.weather.as_deref(),
            self.player.as_ref(),
            &self.placed_to_save(),
            cam,
            self.session.duty.as_ref(),
            &name,
        );
        sit.name_chosen = named.is_some();
        let rel = rel_dir.join(
            out.file_name()
                .map(|f| f.to_os_string())
                .unwrap_or_else(|| format!("Slot {n}.osn").into()),
        );
        match save_or_fallback(&sit, &out, rel.as_path()) {
            Ok(out) => {
                let journey = self.session.journey.as_ref().map(|j| j.saved_text());
                crate::journey::save_beside(&out, journey.as_deref());
                match self.player.as_ref() {
                    Some(p) => crate::situation::save_script_textures(&out, &p.vehicle),
                    None => {
                        crate::situation::write_script_textures(&out, &[] as &[(&[u8], u32, u32)])
                    }
                }
                log::info!(
                    "saved situation {} ({} vehicles)",
                    out.display(),
                    sit.vehicles.len()
                );
                self.service_msg = Some(match &named {
                    Some(name) => (omsi_ui::tr("Saved as \"{}\"").replace("{}", name), 4.0),
                    None => (
                        format!("Saved as slot {n}: the launcher continues from it"),
                        4.0,
                    ),
                });
            }
            Err(e) => {
                log::warn!("saving {}: {e}", out.display());
                self.service_msg = Some((format!("Could not save ({e})"), 5.0));
            }
        }
    }
}

/// The folder of a map's save slots, inside the map's folder in the content folder (the
/// launcher reads it as well: `omsi_launcher_lib::saved_situations`).
pub(crate) const SAVES: &str = "Saves";
pub(crate) const NAME_MAX: usize = 60;

pub(crate) fn newer_quicksave(main: PathBuf, fallback: Option<PathBuf>) -> Option<PathBuf> {
    let age = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let file = match fallback {
        Some(f) if f.exists() && (!main.exists() || age(&f) > age(&main)) => f,
        _ => main,
    };
    file.exists().then_some(file)
}

/// (`over` keeps its number, "Slot 3" stays the third, and its chosen name unless one is
/// `typed`; a new slot takes the first number free in both folders: none is given twice)
pub(crate) fn slot_target(
    dir: &Path,
    fallback: Option<&Path>,
    over: Option<omsi_launcher_lib::SavedSituation>,
    typed: Option<String>,
) -> Option<(String, PathBuf, Option<String>)> {
    let typed = typed
        .map(|t| {
            t.trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(NAME_MAX)
                .collect::<String>()
        })
        .filter(|t| !t.is_empty());
    let named = typed.or_else(|| over.as_ref().filter(|s| s.chosen).map(|s| s.name.clone()));
    let number_of = |f: &Path| {
        f.file_stem().and_then(|s| {
            s.to_string_lossy()
                .strip_prefix("Slot ")
                .and_then(|n| n.trim().parse::<usize>().ok())
        })
    };
    let taken = |n: usize| {
        dir.join(format!("Slot {n}.osn")).exists()
            || fallback.is_some_and(|f| f.join(format!("Slot {n}.osn")).exists())
    };
    let (n, out) = match over.map(|s| s.file) {
        Some(f) => match number_of(&f) {
            Some(n) => (n.to_string(), f),
            None => (
                f.file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default(),
                f,
            ),
        },
        None => {
            let n = (1..10_000).find(|n| !taken(*n))?;
            (n.to_string(), dir.join(format!("Slot {n}.osn")))
        }
    };
    Some((n, out, named))
}

/// Save `sit` to `out`; where that folder takes no file, to `rel` under the fallback folder
/// (`startup::save_fallback_dir`) instead (#1673). The file written.
fn save_or_fallback(
    sit: &omsi_content::situation::Situation,
    out: &Path,
    rel: &Path,
) -> std::io::Result<PathBuf> {
    let first = out
        .parent()
        .map(std::fs::create_dir_all)
        .unwrap_or(Ok(()))
        .and_then(|_| sit.save(out));
    let e = match first {
        Ok(()) => return Ok(out.to_path_buf()),
        Err(e) => e,
    };
    let Some(alt) = crate::startup::save_fallback_dir()
        .map(|f| f.join(rel))
        .filter(|a| a != out)
    else {
        return Err(e);
    };
    log::warn!(
        "saving {}: {e}; saved into {} instead",
        out.display(),
        alt.display()
    );
    if let Some(d) = alt.parent() {
        std::fs::create_dir_all(d)?;
    }
    sit.save(&alt)?;
    Ok(alt)
}

/// The autosave before.
#[derive(Default)]
pub(crate) struct Autosave {
    /// The play time (`clock.run_time`).
    at: f64,
    /// Whether the bus has driven since then.
    drove: bool,
}

/// Whether the setting `autosave` asks for a save `since` seconds of play after the last one;
/// `stopped`: the bus has driven since then and stands.
fn autosave_due(setting: &str, since: f64, stopped: bool) -> bool {
    match setting {
        "off" => false,
        // (stop and go in a jam does not save at every halt)
        "stop" => stopped && since >= 60.0,
        minutes => since >= 60.0 * minutes.parse().unwrap_or(5.0),
    }
}

/// The last situation put together, not yet written.
struct LastSituation {
    sit: omsi_content::situation::Situation,
    out: PathBuf,
    rel: PathBuf,
    textures: Vec<(Vec<u8>, u32, u32)>,
    journey: Option<String>,
}

impl LastSituation {
    /// The file written.
    fn write(self) -> Option<PathBuf> {
        let _one = SAVING.lock();
        match save_or_fallback(&self.sit, &self.out, &self.rel) {
            Ok(out) => {
                crate::situation::write_script_textures(&out, &self.textures);
                crate::journey::save_beside(&out, self.journey.as_deref());
                log::info!("saved the last situation {}", out.display());
                Some(out)
            }
            Err(e) => {
                log::warn!("saving {}: {e}", self.out.display());
                None
            }
        }
    }
}

/// Held while the last situation is written: an autosave on its thread and a save on the
/// frame's thread never write the same files at once.
static SAVING: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

#[cfg(test)]
#[path = "saves_tests.rs"]
mod tests;
