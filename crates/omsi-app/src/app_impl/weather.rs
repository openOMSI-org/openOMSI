//! The weather: the Weather folder's, the custom one, the slow change, and METAR.

use super::*;

/// The seconds of the day a weather report takes to come in.
const REPORT_SECS: f32 = 60.0;

/// A `.owt` loaded at once starts with that preset's own road wetness, just as it does at
/// session start. One arriving through the weather cycle keeps the film already on the road:
/// the frame's rain/sun model dries or soaks it from there (#3878).
fn wetness_after_preset(current: f32, to: &omsi_content::weather::Weather, secs: f32) -> f32 {
    if secs <= 1.0 {
        crate::weather_setup::initial_wetness(to)
    } else {
        current
    }
}

impl App {
    /// Change the weather in force by hand: `f` changes a copy of it, which takes the place of
    /// the weather at once (a change on its way and the weather cycle stop: this is the
    /// weather now). The sky's clouds are made again when their type changed.
    pub(crate) fn edit_weather(&mut self, f: impl FnOnce(&mut omsi_content::weather::Weather)) {
        if self
            .net
            .lan
            .as_ref()
            .is_some_and(|l| l.role == omsi_net::Role::Client)
        {
            self.service_msg = Some(("In a LAN session the host sets the weather".into(), 3.0));
            return;
        }
        if self.metar_locked() {
            self.service_msg = Some((
                "The weather cannot be changed while the METAR sync is on".into(),
                3.0,
            ));
            return;
        }
        let mut w = self.session.weather.clone().unwrap_or_default();
        if w.precip.len() < 5 {
            w.precip.resize(5, 0.0);
        }
        f(&mut w);
        let brightness = crate::weather_setup::custom_weather(self.args.weather.as_deref())
            .map(|c| c.brightness)
            .unwrap_or(1.0);
        let custom =
            crate::weather_setup::CustomWeather::from_weather(&w, brightness, self.session.wetness);
        self.set_custom_weather(custom);
    }

    pub(crate) fn set_custom_weather(&mut self, mut custom: crate::weather_setup::CustomWeather) {
        if self
            .net
            .lan
            .as_ref()
            .is_some_and(|l| l.role == omsi_net::Role::Client)
        {
            self.service_msg = Some(("In a LAN session the host sets the weather".into(), 3.0));
            return;
        }
        if self.metar_locked() {
            self.service_msg = Some((
                "The weather cannot be changed while the METAR sync is on".into(),
                3.0,
            ));
            return;
        }
        custom.normalize();
        // (the weather set by hand is the weather now: the physical model of the "natural"
        // weather stops, or its next step put its own back at once)
        self.session.sky.model = None;
        self.session.metar_rx = None;
        self.session.metar_once = false;
        let spec = custom.encode();
        let to = custom.to_weather();
        let clouds_changed = self
            .session
            .weather
            .as_ref()
            .is_none_or(|w| w.clouds.0.trim() != to.clouds.0.trim());
        self.args.weather = Some(spec.clone());
        self.session.weather_blend = None;
        self.session.weather_cycle = None;
        self.session.wetness = custom.road_wetness;
        if let Some(w) = self.world.as_ref() {
            w.settings.set_snow(to.snow);
        }
        omsi_sim::host::set_ambient_weather(to.temp.0, to.temp.1);
        crate::weather_setup::publish_page_weather(&to);
        self.session.weather = Some(to);
        if clouds_changed {
            if let (Some(r), Some(scene)) = (self.renderer.as_ref(), self.scene.as_mut()) {
                crate::weather_setup::setup_sky(
                    &self.args,
                    r,
                    scene,
                    self.session.envir.as_ref(),
                    self.session.weather.as_ref(),
                    &mut self.session.sky.clouds,
                );
            }
        }
        self.follow_date();
        if let Some(l) = self
            .net
            .lan
            .as_mut()
            .filter(|l| l.role == omsi_net::Role::Host)
        {
            l.set_weather_over(&spec, 1.0);
        }
        self.service_msg = Some(("Weather: Custom weather".into(), 2.0));
    }

    pub(crate) fn next_weather(&mut self) {
        self.step_weather();
    }

    /// The next (`dir` 1) or previous (-1) weather of the Weather folder, round the ends.
    pub(crate) fn step_weather(&mut self) {
        if self
            .net
            .lan
            .as_ref()
            .map(|l| l.role == omsi_net::Role::Client)
            .unwrap_or(false)
        {
            self.service_msg = Some(("In a LAN session the host sets the weather".into(), 3.0));
            return;
        }
        let mut files: Vec<String> = omsi_cfg::read_dir_merged("Weather")
            .into_iter()
            .filter(|p| {
                p.extension()
                    .map(|e| e.eq_ignore_ascii_case("owt"))
                    .unwrap_or(false)
            })
            .filter_map(|p| {
                p.file_name()
                    .map(|n| format!("Weather/{}", n.to_string_lossy()))
            })
            .collect();
        files.sort();
        files.dedup();
        if files.is_empty() {
            return;
        }
        let cur = self
            .args
            .weather
            .clone()
            .unwrap_or_default()
            .replace('\\', "/")
            .to_ascii_lowercase();
        let i = files
            .iter()
            .position(|f| f.to_ascii_lowercase() == cur)
            .map(|i| (i + 1) % files.len())
            .unwrap_or(0);
        self.change_weather(Some(files[i].clone()), true, 1.0);
    }

    /// Go over to weather `file` (None: the map's default) in `secs` of the day (see
    /// `weather_cycle`); a host tells the others (`share`), who come over to it the same way.
    /// The player's own choice comes at once, as in Omsi.exe (the weather dialog loads the
    /// .owt and applies it straight away, 0x6828e0 -> 0x754c80); the cycle blends it in.
    pub(crate) fn change_weather(&mut self, file: Option<String>, share: bool, secs: f32) {
        if self.metar_locked() {
            self.service_msg = Some((
                "The weather cannot be changed while the METAR sync is on".into(),
                3.0,
            ));
            return;
        }
        self.session.metar_rx = None;
        self.session.metar_once = false;
        let from = self.session.weather.clone().unwrap_or_default();
        self.args.weather = file.clone();
        let (to, model) = crate::weather_setup::load_weather_run(&self.args);
        self.session.wetness = wetness_after_preset(self.session.wetness, &to, secs);
        self.session.sky.model = model;
        let name = to.name.clone();
        self.session.weather_blend = Some(crate::weather_cycle::Blend::new(from, to, secs));
        if share {
            // (a host: the others take it up with its next clock message)
            if let (Some(l), Some(f)) = (self.net.lan.as_mut(), file.as_ref()) {
                l.set_weather_over(&omsi_content::own_weather::told(f), secs);
            }
        }
        log::info!("weather: going over to {file:?} ({name})");
        self.service_msg = Some((
            omsi_ui::i18n::tr_fill_words("Weather: {name}", &[("{name}", &name)]),
            4.0,
        ));
    }

    /// The weather this frame: a change coming in, and the cycle's next one (`secs` of the
    /// day went by; in LAN play only the host's cycle runs, the others follow it).
    pub(crate) fn tick_weather(&mut self, secs: f32, real_secs: f32) {
        if let Some(b) = self.session.weather_blend.as_mut() {
            let (w, clouds_changed, done) = b.step(secs);
            self.session.weather = Some(w);
            if done {
                self.session.weather_blend = None;
            }
            if clouds_changed {
                if let (Some(r), Some(scene)) = (self.renderer.as_ref(), self.scene.as_mut()) {
                    crate::weather_setup::setup_sky(
                        &self.args,
                        r,
                        scene,
                        self.session.envir.as_ref(),
                        self.session.weather.as_ref(),
                        &mut self.session.sky.clouds,
                    );
                }
            }
        }
        // the physical model goes on with the clock (unless a change is coming in)
        if self.session.weather_blend.is_none() {
            if let Some(w) = self
                .session
                .sky
                .model
                .as_mut()
                .map(|m| m.refresh(&self.clock, real_secs))
            {
                let kind_changed = self
                    .session
                    .weather
                    .as_ref()
                    .is_none_or(|old| old.clouds.0 != w.clouds.0);
                self.session.weather = Some(w);
                if kind_changed {
                    if let (Some(r), Some(scene)) = (self.renderer.as_ref(), self.scene.as_mut()) {
                        crate::weather_setup::setup_sky(
                            &self.args,
                            r,
                            scene,
                            self.session.envir.as_ref(),
                            self.session.weather.as_ref(),
                            &mut self.session.sky.clouds,
                        );
                    }
                }
            }
        }
        if let Some(w) = self.session.weather.as_ref() {
            crate::weather_setup::cloud_drift_step(&mut self.session.cloud_drift, w, secs as f64);
        }
        let follows = self
            .net
            .lan
            .as_ref()
            .is_some_and(|l| l.role == omsi_net::Role::Client);
        if follows || self.session.weather_blend.is_some() {
            return;
        }
        if self.metar_locked() {
            return;
        }
        let Some(c) = self.session.weather_cycle.as_mut() else {
            return;
        };
        c.next_in -= secs as f64;
        if c.next_in > 0.0 {
            return;
        }
        c.next_in = c.interval();
        let r = c.rand();
        let all = crate::weather_cycle::installed();
        let now = self.session.weather.clone().unwrap_or_default();
        let now_file = self.args.weather.clone().unwrap_or_default();
        if let Some(next) =
            crate::weather_cycle::pick(&all, &now, &now_file, self.clock.day_month().1, r)
        {
            self.change_weather(Some(next), true, 240.0);
        }
    }

    /// The weather follows the METAR report and cannot be changed (the `metar_sync` setting).
    /// In a LAN session as a client the host's weather counts: the host syncs, not us.
    pub(crate) fn metar_locked(&self) -> bool {
        self.settings.metar_sync
            && !crate::weather_tomorrow::selected(self.args.weather.as_deref())
            && !self
                .net
                .lan
                .as_ref()
                .is_some_and(|l| l.role == omsi_net::Role::Client)
    }

    /// The airport whose report the sync follows: the one chosen, else the one of the weather
    /// in force, else the one nearest the map.
    pub(crate) fn metar_station(&self) -> String {
        crate::weather_setup::metar_sun::selected_station(
            &self.settings.metar_station,
            self.args.weather.as_deref(),
            &self.args.root,
            &self.args.map,
        )
    }

    /// Fetch the selected station once, without turning the ten-minute METAR sync on.
    pub(crate) fn load_metar_once(&mut self) {
        if self
            .net
            .lan
            .as_ref()
            .is_some_and(|l| l.role == omsi_net::Role::Client)
        {
            self.service_msg = Some(("In a LAN session the host sets the weather".into(), 3.0));
            return;
        }
        let icao = self.metar_station();
        self.session.metar_rx = None;
        self.session.metar_once = true;
        let (tx, rx) = std::sync::mpsc::channel();
        self.session.metar_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(crate::weather_setup::try_metar(&icao));
        });
        self.service_msg = Some((
            omsi_ui::i18n::tr_fill(
                "Weather: loading METAR for {station}",
                &[("{station}", &self.metar_station())],
            ),
            4.0,
        ));
    }

    /// Ask the continuous METAR sync to fetch its selected station immediately.
    pub(crate) fn refresh_metar_now(&mut self) {
        if !self.metar_locked() {
            self.load_metar_once();
            return;
        }
        self.session.metar_rx = None;
        self.session.metar_once = false;
        self.session.metar_next = 0.0;
        self.service_msg = Some((
            omsi_ui::i18n::tr_fill(
                "Weather: refreshing METAR for {station}",
                &[("{station}", &self.metar_station())],
            ),
            4.0,
        ));
    }

    /// Freeze the weather currently in force into an editable custom state.
    pub(crate) fn current_weather_as_custom(&mut self) {
        if self.metar_locked() {
            self.service_msg = Some((
                "Turn METAR sync off before editing its current weather".into(),
                3.0,
            ));
            return;
        }
        let Some(w) = self.session.weather.as_ref() else {
            return;
        };
        let brightness = crate::weather_setup::custom_weather(self.args.weather.as_deref())
            .map(|c| c.brightness)
            .unwrap_or(1.0);
        let c =
            crate::weather_setup::CustomWeather::from_weather(w, brightness, self.session.wetness);
        self.set_custom_weather(c);
    }

    /// The weather in force kept as a preset of the player's own ("My weather 1", ...), as
    /// OMSI 2's weather dialog saves the current one. The launcher gives it another name.
    pub(crate) fn save_weather_preset(&mut self) {
        use omsi_content::own_weather::{SaveError, free_name, save};
        let Some(w) = self.session.weather.as_ref() else {
            return;
        };
        let c = crate::weather_setup::CustomWeather::from_weather(w, 1.0, self.session.wetness);
        let saved = omsi_cfg::content_dir()
            .ok_or_else(|| SaveError::Io(std::io::ErrorKind::NotFound.into()))
            .and_then(|dir| {
                let name = free_name(&dir, &omsi_ui::tr("My weather"));
                save(&dir, &name, &c, false).map(|_| name)
            });
        let text = match saved {
            Ok(name) => {
                log::info!("weather: saved as {name:?}");
                omsi_ui::i18n::tr_fill_words("Weather saved: {name}", &[("{name}", &name)])
            }
            Err(e) => {
                log::warn!("weather: not saved: {e}");
                omsi_ui::i18n::tr_fill(
                    "The weather could not be saved: {e}",
                    &[("{e}", &e.to_string())],
                )
            }
        };
        self.service_msg = Some((text, 4.0));
    }

    /// The METAR sync: with it on, the report is downloaded in the background (at once, then
    /// every ten minutes) and the weather goes over to it; `dt` is real seconds.
    pub(crate) fn tick_metar(&mut self, dt: f32) {
        self.session.sky.metar_sun.update(
            self.settings.metar_sun_sync && self.net.lan.is_none(),
            &self.settings.metar_station,
            self.args.weather.as_deref(),
            &self.args.root,
            &self.args.map,
        );
        if crate::weather_tomorrow::selected(self.args.weather.as_deref()) {
            return;
        }
        self.share_start_metar();
        if let Some(rx) = self.session.metar_rx.as_ref() {
            match rx.try_recv() {
                Ok(report) => {
                    let once = self.session.metar_once;
                    self.session.metar_rx = None;
                    self.session.metar_once = false;
                    match report {
                        Some(w) => self.apply_metar(w),
                        None => {
                            self.service_msg =
                                Some(("Weather: no METAR report could be loaded".into(), 4.0))
                        }
                    }
                    if once {
                        return;
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    let once = self.session.metar_once;
                    self.session.metar_rx = None;
                    self.session.metar_once = false;
                    if once {
                        self.service_msg = Some(("Weather: METAR request failed".into(), 4.0));
                        return;
                    }
                }
            }
        }
        if !self.metar_locked() {
            self.session.metar_next = 0.0;
            return;
        }
        self.session.metar_next -= dt as f64;
        if self.session.metar_next > 0.0 {
            return;
        }
        // (a failed download is tried again in a minute)
        self.session.metar_next = 60.0;
        let icao = self.metar_station();
        let (tx, rx) = std::sync::mpsc::channel();
        self.session.metar_rx = Some(rx);
        self.session.metar_once = false;
        std::thread::spawn(move || {
            let _ = tx.send(crate::weather_setup::try_metar(&icao));
        });
    }

    /// A host that started on `metar:<ICAO>` tells the players the report's values as soon as
    /// they are there (they cannot download it by the station's name: only the host syncs).
    fn share_start_metar(&mut self) {
        let Some(l) = self
            .net
            .lan
            .as_mut()
            .filter(|l| l.role == omsi_net::Role::Host)
        else {
            return;
        };
        if !l.weather().to_ascii_lowercase().starts_with("metar:") {
            return;
        }
        if let Some(wire) = self
            .session
            .weather
            .as_ref()
            .and_then(crate::weather_setup::report_wire)
        {
            l.set_weather(&wire);
        }
    }

    /// Go over to the weather of a METAR report that came in.
    fn apply_metar(&mut self, to: omsi_content::weather::Weather) {
        self.session.metar_next = 600.0;
        let file = to.path.to_string_lossy().to_string();
        // (what the players are told: the report's values, which they make the weather from)
        let wire = crate::weather_setup::report_wire(&to).unwrap_or_else(|| file.clone());
        self.apply_report_weather(to, Some(file), &wire);
    }

    pub(crate) fn apply_report_weather(
        &mut self,
        to: omsi_content::weather::Weather,
        selection: Option<String>,
        wire: &str,
    ) {
        let name = to.name.clone();
        let from = self.session.weather.clone().unwrap_or_default();
        self.session.sky.model = None;
        if let Some(w) = self.world.as_ref() {
            w.settings.set_snow(to.snow);
        }
        omsi_sim::host::set_ambient_weather(to.temp.0, to.temp.1);
        crate::weather_setup::publish_page_weather(&to);
        if let Some(file) = selection {
            self.args.weather = Some(file);
        }
        self.session.weather_cycle = None;
        self.session.weather_blend = Some(crate::weather_cycle::Blend::new(from, to, REPORT_SECS));
        if let Some(l) = self
            .net
            .lan
            .as_mut()
            .filter(|l| l.role == omsi_net::Role::Host)
        {
            l.set_weather_over(wire, REPORT_SECS);
        }
        log::info!("weather: applying report ({name})");
        self.service_msg = Some((
            omsi_ui::i18n::tr_fill_words("Weather: {name}", &[("{name}", &name)]),
            4.0,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preset_loaded_at_once_takes_its_own_ground_wetness() {
        let mut dry = omsi_content::weather::Weather::default();
        dry.ground_wet = [0.0; 3];
        assert_eq!(wetness_after_preset(0.9, &dry, 1.0), 0.0);
    }

    #[test]
    fn a_weather_cycle_keeps_the_current_road_film() {
        let mut dry = omsi_content::weather::Weather::default();
        dry.ground_wet = [0.0; 3];
        assert_eq!(wetness_after_preset(0.9, &dry, 240.0), 0.9);
        assert_eq!(wetness_after_preset(0.9, &dry, 60.0), 0.9);
    }

    #[test]
    fn a_rainy_preset_loaded_at_once_starts_with_its_rain() {
        let mut rain = omsi_content::weather::Weather::default();
        rain.precip = vec![2.0, 255.0];
        rain.ground_wet = [0.0; 3];
        assert_eq!(wetness_after_preset(0.0, &rain, 1.0), 1.0);
    }
}
