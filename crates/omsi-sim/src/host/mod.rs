//! Script host for road vehicles: system variables, callbacks, sound triggers.

use crate::SimClock;
use crate::scripttex::{FontTable, ScriptTexture};
use crate::texttex::FontLibrary;
use omsi_script::{Host, NameId, Stacks, State, SysVar};
use omsi_vehicle::hof::Hof;
use parking_lot::Mutex;
use std::sync::Arc;

mod draw;
pub mod extended;
pub(crate) mod file_triggers;
mod info;

/// How many stops a page's departures are kept for at the same time (`omsi.getDepartures`).
pub const MAX_HTML_DEPARTURE_STOPS: usize = 8;

/// `wearlifespan` of a vehicle that does not wear (OMSI: every AI vehicle, and the
/// player's with the maintenance option "infinite").
pub const AI_WEAR_LIFESPAN: f32 = 1.5e6;

#[derive(Default)]
pub struct VehicleHost {
    /// The paint scheme the vehicle is made with (`Some(None)`: the model's own textures),
    /// set before it is made: `Colorscheme` is there for its `{init}`, the scheme's
    /// `[setvar]`s come after it, as in Omsi.exe. None: not known yet (`apply_paint_vars`
    /// later).
    pub paint_scheme: Option<Option<usize>>,
    /// Fleet number and registration chosen by the vehicle dialog. They are copied to the
    /// script's `number` / `ident` strings before `{init}`, like Omsi.exe does.
    pub initial_number: Option<String>,
    pub initial_ident: Option<String>,
    /// Variables the player chose for this vehicle before it was made - the launcher's
    /// onboard computer (an IBIS unit the repaint does not name), a door or mirror type.
    /// They are set before `{init}` reads them and stay over the paint scheme's own
    /// `[setvar]`s every frame (`scheme_overrides`), as `--setvar` does after the spawn.
    pub initial_vars: Vec<(String, f32)>,
    /// A time of day a script wrote to `(S.S.Time)` this frame: the game's clock takes it.
    pub time_written: Option<f64>,
    pub clock: SimClock,
    /// The game or LAN host supplies the AI clock; do not advance it a second time.
    pub external_ai_clock: bool,
    pub mouse: (f32, f32),
    pub precip_type: f32,
    /// The weather's precipitation strength (0..1) whatever its type, as the scripts'
    /// `PrecipRate` system variable reads it (Omsi.exe 0x6ff020: strength / 255, also
    /// while nothing falls); what does fall is [`VehicleHost::falling_precip`].
    pub precip_rate: f32,
    /// World-space weather air velocity (m/s), used by water on the glass.
    pub wind: glam::Vec3,
    /// `StreetCond`: how the road under the vehicle is - 0 dry, 1 wet, 2 covered in snow,
    /// and everything in between. The engine feeds it like `Dirt_Norm` (no varlist declares
    /// it); the stock sound configurations fade `Sounds\WetLane_1.wav` in over 0 … 1 and
    /// `WetLane_2.wav` over 1 … 2, and `spray.osc` raises the wheel spray while it is
    /// between 1 and 2.
    pub street_cond: f32,
    /// The road is under snow (a snowfall or the weather's `[snowOnRoad]`). `StreetCond`
    /// alone cannot say: 1.0 is both a soaked road and snow with no water on it, and the
    /// tyres' grip (`road_grip_for`) must not take a snow cover for a film that freezes.
    pub snow_on_road: bool,
    /// The water standing in the road's puddles, 0 … 255: the weather's `Bodennaesse` (the
    /// third `[groundwet]` value), which OMSI's tyres meet on a texture with `[puddles]`.
    pub standing_water: f32,
    /// How much of the vehicle rolls off the road (0..1): its wheels' share on grass, earth
    /// or gravel, a muddy one counted whole (set from what the wheels roll on, see
    /// `omsi_scene::wheel_surface`). The body soils with it (`update_dirt`).
    pub offroad: f32,
    /// People aboard (`humans_count`), set by whoever carries them.
    pub humans_count: f32,
    /// 1 while the vehicle drives a timetable duty (`schedule_active`).
    pub schedule_active: f32,
    /// The odometer's reading when the session began (km).
    pub km_base: f64,
    pub temperature: f32,
    pub abs_humidity: f32,
    pub sun_alt: f32,
    /// Vehicle orientation `[roll, pitch, yaw]` (rad) and longitudinal road gradient angle
    /// (rad), updated each frame by `VehicleInstance::update`. The orientation callbacks
    /// accept OMSI's consist index, but only the vehicle running the script is supported.
    pub vehicle_angles: [f32; 3],
    /// Gradient of the plane through the tyre contacts (rad), not the body's pitch.
    pub road_gradient: f32,
    /// Last collision: position (vehicle frame, m) and energy (kJ), for the coll_* sysvars.
    /// The energy is this frame's crash: the vehicle clears it once its `collision` block
    /// has run.
    pub coll_pos: [f32; 3],
    pub coll_energy: f32,
    /// `wearlifespan`: how long wearing parts last, 1 = normal. It scales every random
    /// lifetime the scripts draw (rear-door automatic, bulbs, the matrix display). At 0 the
    /// SD200's rear door was "worn out" on its first closing and reopened by itself with the
    /// opening sound from then on.
    pub wear_lifespan: f32,
    /// Ground height (m) under a point given in the vehicle frame, minus the vehicle's own
    /// height: filled every frame by `VehicleInstance::update` for `GetHeightAbovePoint`.
    pub ground_probe: Option<Arc<dyn Fn(f32, f32, f32) -> f32 + Send + Sync>>,
    /// People standing on each `paths.cfg` link inside the cabin (`GetHumanCountOnPathLink`).
    pub humans_on_path_link: Vec<u32>,
    /// People sitting on each `[passpos]` (`GetHumanCountOnSeat`).
    pub humans_on_seat: Vec<u32>,
    /// Callbacks a script asked for that this host does not provide (reported once each).
    unknown_callbacks: Vec<String>,
    /// Per name of the program (`NameId`): the callback it was found to be, as
    /// `Cb as u8 + 1` (0: not looked at yet).
    callback_ids: Vec<u8>,
    pub auto_clutch: f32,
    pub no_sound: f32,
    pub fired_triggers: Vec<String>,
    /// How often the driver has pressed the horn (`count_horn`; heard through
    /// `horn_events::HornEvents`).
    pub honks: u32,
    /// Mirrors accept sound events from their owner, never from their local scripts.
    pub remote_sound_triggers: bool,
    /// Enabled by LAN for vehicles this machine owns. Independent of local audio drains.
    pub capture_sound_triggers: bool,
    pub network_sound_triggers: Vec<(String, Option<String>, Option<Vec<f32>>)>,
    /// `(T.F.x)` triggers (lower case) whose last file sent to the other players was blank:
    /// a blank frees the entry, so another one changes nothing there, and the MB_C2 gearbox
    /// says `" "` in every frame in neutral - sent each time, it filled the LAN sound queue.
    blank_file_sent: hashbrown::HashSet<String>,
    /// Triggers (lower case) whose sounds read variables in their volume curves: when one
    /// fires, the variables of that moment are kept in `fired_trigger_vars` (the door's
    /// hit sound reads `doorSpeed_<n>`, which the script turns round right after it).
    pub snapshot_triggers: hashbrown::HashSet<String>,
    pub fired_trigger_vars: Vec<(String, Vec<f32>)>,
    /// `(T.F.name)` triggers of this frame: (trigger, sound file relative to the sound folder).
    pub fired_file_triggers: Vec<(String, String)>,
    /// The count of the `(T.F.name)` triggers since the vehicle was made (never cleared): a
    /// key's press is seen to have played a recording, whenever its frame's list is taken.
    pub file_triggers: file_triggers::FileTriggers,
    pub messages: Vec<String>,
    /// The latest `$msg` and the play time (`SimClock::run_time`) it was last said at: OMSI
    /// writes the latest on the screen, and the game shows the player's bus's as a note
    /// while it is fresh ([`VehicleHost::fresh_message`]).
    pub last_message: Option<(String, f64)>,
    /// Fonts registered by `GetFontIndex` (index = position), loaded through `font_lib`.
    pub fonts: FontTable,
    pub font_lib: Option<Arc<Mutex<FontLibrary>>>,
    /// Optional local replacement for missing fonts of this vehicle only.
    pub font_fallback: Option<String>,
    /// `[scripttexture]` images drawn by the `ST*` callbacks.
    pub script_textures: Vec<ScriptTexture>,
    /// LAN copies receive script textures from their owner; their scripts may read but
    /// must never create, lock, load, filter, or draw these surfaces locally.
    pub remote_script_textures: bool,
    /// Folder for `STLoadTex` paths (the vehicle directory).
    pub content_dir: std::path::PathBuf,
    /// The folder of each device fitted into the vehicle and its first script texture: its
    /// scripts' `ST*` callbacks count from there.
    pub devices: Vec<(std::path::PathBuf, usize)>,
    first_texture: usize,
    /// Depot file (termini, bus stop strings, IBIS trips) behind the `Get*` callbacks.
    pub hof: Option<Arc<Hof>>,
    /// The map's ticket pack for `GetTicketName/Value`.
    pub tickets: Option<Arc<omsi_content::tickets::TicketPack>>,
    /// Coins the driver handed out with `GiveChangeCoin` (the money system's coin index, as
    /// the script gives it), taken by the passenger system.
    pub change_coins: Vec<usize>,
    /// The script's `number` string variable (the fleet number): `NrSpecRandom` is
    /// specific to it.
    pub number_var: Option<u32>,
    /// What the bus radio plays (`GetRadioName`, `GetRadioSong`): the station's name and
    /// the title it gives, both empty while the radio is off. The game fills them.
    pub radio_name: String,
    pub radio_song: String,
    /// Timetable information for the `GetTT*` callbacks (line, delay in s, stops).
    pub tt_line: String,
    pub tt_delay: f32,
    pub tt_stops: Vec<(String, f32, f32)>,
    /// The map objects of `tt_stops` (0: not known).
    pub tt_stop_ids: Vec<i64>,
    pub tt_terminus_index: i32,
    pub tt_busstop_index: i32,
    /// The next buses due at the bus stop a scenery object belongs to (its `[varparent]`),
    /// soonest first, for the `GetArrBus*` callbacks of the stop's departure displays.
    pub arrivals: Vec<Arrival>,
    /// Route, line and destination requests of the vehicle's HTML pages, taken by the game
    /// (`VehicleInstance::take_html_requests`).
    pub html_requests: Vec<crate::htmltex::HtmlRequest>,
    /// The departures the game made for the stops the pages asked for (`omsi.getDepartures`),
    /// by key (trimmed, lower case): (line, destination, timestamp), soonest first.
    pub html_departures: std::collections::HashMap<String, Vec<crate::vehicle_api::Departure>>,
    /// Which board generation of the game `html_departures` is from.
    pub html_departures_gen: u64,
    /// The stops the pages asked departures for, taken by the game: the `MAX_HTML_DEPARTURE_STOPS`
    /// asked most recently, the oldest first (see [`VehicleHost::want_departures`]).
    pub html_departure_wants: Vec<String>,
    pub extended: extended::ExtendedScriptHost,
}

/// A bus due at a stop (`GetArrBusLine`, `GetArrBusTerminus`, `GetArrBusTimeDiff`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Arrival {
    pub line: String,
    pub terminus: String,
    /// Seconds until it arrives: its timetable time plus its delay, less the time of day.
    /// Negative once it is due and not there yet (the stock display shows 0 and blinks).
    pub due: f32,
}

/// The callbacks the host provides (`(M.V.name)`, by their lower-case names): a script's
/// call is matched to one once per name of its program (`VehicleHost::callback_kind`), not
/// compared with every name on every call - the matrix displays call them for every pixel.
macro_rules! callbacks {
    ($($v:ident = $n:literal,)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        enum Cb {
            $($v,)*
        }

        impl Cb {
            const ALL: &'static [Cb] = &[$(Cb::$v,)*];

            fn name(self) -> &'static str {
                match self {
                    $(Cb::$v => $n,)*
                }
            }

            fn of(lname: &str) -> Option<Cb> {
                match lname {
                    $($n => Some(Cb::$v),)*
                    _ => None,
                }
            }
        }

        /// The `(M.V.…)` callbacks this host answers (lower case); anything else reads 0.
        pub const PROVIDED_CALLBACKS: &[&str] = &[$($n,)*];
    };
}

callbacks! {
    GetFontIndex = "getfontindex",
    TextLength = "textlength",
    StNewTex = "stnewtex",
    StLock = "stlock",
    StUnlock = "stunlock",
    StFilter = "stfilter",
    StSetColor = "stsetcolor",
    StDrawPixel = "stdrawpixel",
    StDrawRect = "stdrawrect",
    StTextOut = "sttextout",
    StReadPixel = "streadpixel",
    StGetR = "stgetr",
    StGetG = "stgetg",
    StGetB = "stgetb",
    StGetA = "stgeta",
    StCopyColor = "stcopycolor",
    StLoadTex = "stloadtex",
    GetRouteIndex = "getrouteindex",
    GetRouteTerminusIndex = "getrouteterminusindex",
    GetTerminusCode = "getterminuscode",
    GetTerminusIndex = "getterminusindex",
    GetTerminusString = "getterminusstring",
    GetBusstopCount = "getbusstopcount",
    GetRouteBusstopIdent = "getroutebusstopident",
    GetBusstopIndex = "getbusstopindex",
    GetBusstopString = "getbusstopstring",
    GetDepotStringGlobal = "getdepotstringglobal",
    GetTTLineString = "getttlinestring",
    GetTTDelay = "getttdelay",
    GetTTBusstopCount = "getttbusstopcount",
    GetTTBusstopIndex = "getttbusstopindex",
    GetTTerminusIndex = "gettterminusindex",
    GetTTTerminusIndex = "getttterminusindex",
    GetHeightAbovePoint = "getheightabovepoint",
    GetHumanCountOnPathLink = "gethumancountonpathlink",
    GetTTBusstopName = "getttbusstopname",
    GetTTBusstopDep = "getttbusstopdep",
    GetTTBusstopArr = "getttbusstoparr",
    GiveChangeCoin = "givechangecoin",
    NrSpecRandom = "nrspecrandom",
    GetTicketName = "getticketname",
    GetTTicketName = "gettticketname",
    GetTicketValue = "getticketvalue",
    GetHumanCountOnSeat = "gethumancountonseat",
    GetArrBusLine = "getarrbusline",
    GetArrBusTerminus = "getarrbusterminus",
    GetArrBusTimeDiff = "getarrbustimediff",
    GetRadioName = "getradioname",
    GetRadioSong = "getradiosong",
    GetRoll = "getroll",
    GetPitch = "getpitch",
    GetYaw = "getyaw",
    GetRoadGradientPercent = "getroadgradientpercent",
    GetRoadGradientAngle = "getroadgradientangle",
    GetMass = "getmass",
    SetMass = "setmass",
    SetDifflock = "setdifflock",
    GetDifflock = "getdifflock",
    RaycastEnvir = "raycast_envir",
    RaycastAi = "raycast_ai",
    SetDroppoint = "setdroppoint",
    GetDroppoint = "getdroppoint",
    GetReflection = "getreflection",
    SetReflection = "setreflection",
    GetHumanIdOnPathLink = "gethumanidonpathlink",
}

/// The weather's air temperature and humidity (bits of two f32), known before any vehicle
/// is made: the `{init}` of a bus reads `Weather_Temperature` for its engine and cabin (the
/// PAZ and LAZ carburettor engines, every heater script). Set by the game whenever the
/// weather is loaded or changes; NaN until then.
static AMBIENT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX);

/// Tell vehicles made from now on what the weather is (see [`VehicleHost::new`]).
pub fn set_ambient_weather(temperature: f32, abs_humidity: f32) {
    let bits = ((temperature.to_bits() as u64) << 32) | abs_humidity.to_bits() as u64;
    AMBIENT.store(bits, std::sync::atomic::Ordering::Relaxed);
}

/// The weather's temperature (°C) and absolute humidity, once a weather has been set.
pub fn ambient_weather() -> Option<(f32, f32)> {
    let bits = AMBIENT.load(std::sync::atomic::Ordering::Relaxed);
    (bits != u64::MAX).then(|| {
        (
            f32::from_bits((bits >> 32) as u32),
            f32::from_bits(bits as u32),
        )
    })
}

impl VehicleHost {
    /// An action or a cab button of the driver's: a press of the horn is counted (its
    /// release, `horn_off`, is not).
    pub fn count_horn(&mut self, action: &str) {
        self.honks += action.eq_ignore_ascii_case("horn") as u32;
    }

    /// How hard it rains or snows (0..1): the strength while something falls (a
    /// `PrecipType` other than 0), else nothing - Omsi.exe wets the glass only then
    /// (0x7d22d8).
    pub fn falling_precip(&self) -> f32 {
        if self.precip_type as i32 == 0 {
            0.0
        } else {
            self.precip_rate
        }
    }

    pub fn trigger_mark(&self) -> (usize, usize, usize, usize) {
        (
            self.fired_triggers.len(),
            self.fired_trigger_vars.len(),
            self.network_sound_triggers.len(),
            self.fired_file_triggers.len(),
        )
    }

    pub fn drop_triggers_since(
        &mut self,
        mark: (usize, usize, usize, usize),
        mut drop_if: impl FnMut(&str) -> bool,
    ) {
        fn filter_tail<T>(
            vec: &mut Vec<T>,
            start: usize,
            mut name: impl FnMut(&T) -> &str,
            mut drop_if: impl FnMut(&str) -> bool,
        ) {
            if start < vec.len() {
                let tail = vec.split_off(start);
                vec.extend(tail.into_iter().filter(|item| !drop_if(name(item))));
            }
        }
        filter_tail(&mut self.fired_triggers, mark.0, |s| s, &mut drop_if);
        filter_tail(
            &mut self.fired_trigger_vars,
            mark.1,
            |(s, _)| s,
            &mut drop_if,
        );
        filter_tail(
            &mut self.network_sound_triggers,
            mark.2,
            |(s, _, _)| s,
            &mut drop_if,
        );
        filter_tail(
            &mut self.fired_file_triggers,
            mark.3,
            |(s, _)| s,
            &mut drop_if,
        );
    }

    /// The latest `$msg` of the scripts when it was said no more than `secs` seconds of play
    /// ago: a script repeating it keeps it fresh.
    pub fn fresh_message(&self, secs: f64) -> Option<&str> {
        let (text, at) = self.last_message.as_ref()?;
        (self.clock.run_time - at <= secs && !text.trim().is_empty()).then_some(text.as_str())
    }

    /// An announcement of the game itself (`timetable_run::spoken`), `file` from the folder of
    /// the vehicle's sounds: heard as a script's `(T.F.)`, but not counted as one.
    pub fn announce(&mut self, file: &str) {
        const TRIGGER: &str = "openomsi_announcement";
        self.record_network_sound(TRIGGER, Some(file));
        (self.fired_file_triggers).push((TRIGGER.to_string(), file.to_string()));
    }

    fn record_network_sound(&mut self, name: &str, file: Option<&str>) {
        if self.capture_sound_triggers {
            if self.network_sound_triggers.len() < 512 {
                self.network_sound_triggers
                    .push((name.to_owned(), file.map(str::to_owned), None));
            } else {
                log::warn!("LAN sound event queue is full");
            }
        }
    }

    /// A page asked for the departures of stop `key` (trimmed, lower case). The game keeps the
    /// stops asked most recently: one asked again moves to the back, a new one past the limit
    /// pushes out the one asked longest ago. (A fixed first-come list stayed full for good, and
    /// every later stop - the bus drives on to new ones - got no departures at all.)
    pub fn want_departures(&mut self, key: String) {
        if let Some(i) = self.html_departure_wants.iter().position(|k| *k == key) {
            let k = self.html_departure_wants.remove(i);
            self.html_departure_wants.push(k);
            return;
        }
        if self.html_departure_wants.len() >= MAX_HTML_DEPARTURE_STOPS {
            self.html_departure_wants.remove(0);
        }
        self.html_departure_wants.push(key);
    }

    pub fn new(clock: SimClock) -> Self {
        // the weather is there before {init} runs: made at 0 °C (the value before the first
        // weather update) every engine was cold, and the PAZ's carburettor engine, which
        // wants its choke below 0 °C, caught and died again on the key
        let (temperature, abs_humidity) = ambient_weather().unwrap_or((0.0, 0.0));
        // `AutoClutch` is 1 unless OMSI's options say `[no_automaticClutch]` (the exe sets
        // 1.0 before reading them): the manual gearboxes of the Sprinters, the PAZ and the
        // LAZ work their clutch themselves then, and at 0 every gear a driver without a
        // clutch pedal put in was thrown out again at once
        Self {
            clock,
            wear_lifespan: AI_WEAR_LIFESPAN,
            auto_clutch: 1.0,
            temperature,
            abs_humidity,
            ..Default::default()
        }
    }

    /// A host for trying the scripts out on a copy of the vehicle's state (the IBIS typist
    /// plans its key presses that way): the clock, weather, depot, tickets and timetable,
    /// but no fonts, script textures or sounds.
    pub fn scratch(&self) -> VehicleHost {
        VehicleHost {
            clock: self.clock.clone(),
            external_ai_clock: self.external_ai_clock,
            initial_vars: self.initial_vars.clone(),
            schedule_active: self.schedule_active,
            humans_count: self.humans_count,
            mouse: self.mouse,
            coll_pos: self.coll_pos,
            coll_energy: self.coll_energy,
            precip_type: self.precip_type,
            precip_rate: self.precip_rate,
            wind: self.wind,
            street_cond: self.street_cond,
            snow_on_road: self.snow_on_road,
            standing_water: self.standing_water,
            offroad: self.offroad,
            temperature: self.temperature,
            abs_humidity: self.abs_humidity,
            sun_alt: self.sun_alt,
            vehicle_angles: self.vehicle_angles,
            road_gradient: self.road_gradient,
            wear_lifespan: self.wear_lifespan,
            humans_on_path_link: self.humans_on_path_link.clone(),
            humans_on_seat: self.humans_on_seat.clone(),
            unknown_callbacks: self.unknown_callbacks.clone(),
            auto_clutch: self.auto_clutch,
            no_sound: self.no_sound,
            content_dir: self.content_dir.clone(),
            hof: self.hof.clone(),
            tickets: self.tickets.clone(),
            tt_line: self.tt_line.clone(),
            tt_delay: self.tt_delay,
            tt_stops: self.tt_stops.clone(),
            tt_stop_ids: self.tt_stop_ids.clone(),
            tt_terminus_index: self.tt_terminus_index,
            tt_busstop_index: self.tt_busstop_index,
            extended: self.extended.scratch(),
            ..Default::default()
        }
    }

    /// The complete system-variable context in `SysVar::ALL` order.
    pub fn system_values(&self) -> [f32; SysVar::ALL.len()] {
        SysVar::ALL.map(|v| self.read_sys_var(v))
    }

    /// An authoritative AI frame context, available before scripts run.
    pub fn apply_ai_system_values(&mut self, values: &[f32; SysVar::ALL.len()]) {
        for (var, value) in SysVar::ALL.into_iter().zip(values) {
            self.assign_sys_var(var, *value);
        }
        self.time_written = None;
        self.external_ai_clock = true;
    }

    /// Shared environment fields; collisions, mouse picking and wear belong to this car.
    pub fn apply_ai_globals(&mut self, values: &[f32; SysVar::ALL.len()]) {
        for (var, value) in SysVar::ALL.into_iter().zip(values) {
            if !matches!(
                var,
                SysVar::CollPosX
                    | SysVar::CollPosY
                    | SysVar::CollPosZ
                    | SysVar::CollEnergy
                    | SysVar::MouseX
                    | SysVar::MouseY
                    | SysVar::WearLifespan
            ) {
                self.assign_sys_var(var, *value);
            }
        }
        self.time_written = None;
        self.external_ai_clock = true;
    }

    /// Apply one system variable, wind included (AI snapshots only; scripts use `set_sys_var`).
    fn assign_sys_var(&mut self, v: SysVar, value: f32) {
        if !value.is_finite() {
            return;
        }
        match v {
            SysVar::Timegap => self.clock.timegap = value,
            SysVar::GetTime => self.clock.run_time = value as f64,
            SysVar::NoSound => self.no_sound = value,
            SysVar::Pause => self.clock.paused = value > 0.5,
            SysVar::Time => {
                self.clock.time = (value as f64).rem_euclid(86400.0);
                self.time_written = Some(self.clock.time);
            }
            SysVar::Day | SysVar::Month | SysVar::Year => {
                let (d, m) = self.clock.day_month();
                let (y, m, d) = match v {
                    SysVar::Day => (self.clock.year, m, value as i32),
                    SysVar::Month => (self.clock.year, value as i32, d),
                    _ => (value as i32, m, d),
                };
                self.clock.set_date(y, m, d);
            }
            SysVar::DayOfYear => {
                self.clock.day_of_year =
                    (value as i32).clamp(1, crate::clock::days_in_year(self.clock.year))
            }
            SysVar::MouseX => self.mouse.0 = value,
            SysVar::MouseY => self.mouse.1 = value,
            SysVar::PrecipType => self.precip_type = value,
            SysVar::PrecipRate => self.precip_rate = value,
            SysVar::CollPosX => self.coll_pos[0] = value,
            SysVar::CollPosY => self.coll_pos[1] = value,
            SysVar::CollPosZ => self.coll_pos[2] = value,
            SysVar::CollEnergy => self.coll_energy = value,
            SysVar::WeatherTemperature => self.temperature = value,
            SysVar::WeatherAbsHum => self.abs_humidity = value,
            SysVar::WearLifespan => self.wear_lifespan = value,
            SysVar::AutoClutch => self.auto_clutch = value,
            SysVar::SunAlt => self.sun_alt = value,
            SysVar::WindSpd => {
                let spd = (value / 3.6).max(0.0);
                let dir = self.wind.truncate();
                let unit = if dir.length_squared() > 1e-8 {
                    dir.normalize()
                } else {
                    glam::Vec2::new(0.0, -1.0)
                };
                self.wind = (unit * spd).extend(self.wind.z);
            }
            // The reader uses `x.atan2(y)`, so the axes are positive here. Negating them
            // made every applied AI wind direction the opposite of the one sent.
            SysVar::WindDir => {
                let spd = self.wind.truncate().length();
                let rad = value.to_radians();
                self.wind = glam::Vec3::new(rad.sin() * spd, rad.cos() * spd, self.wind.z);
            }
            // Derived from `sun_alt`, which is authoritative: the app refreshes it every
            // frame and sends it in the same snapshot. Writing a clamped, lossy sine back
            // would corrupt night altitudes and round-trip even daytime values.
            SysVar::DirectionalLight => {}
        }
    }

    fn read_sys_var(&self, v: SysVar) -> f32 {
        match v {
            SysVar::Timegap => self.clock.timegap,
            SysVar::GetTime => self.clock.run_time as f32,
            SysVar::NoSound => self.no_sound,
            SysVar::Pause => {
                if self.clock.paused {
                    1.0
                } else {
                    0.0
                }
            }
            // seconds since midnight ("Time in seconds", says the stock clock object): every
            // script divides it by 3600 for the hour (IBIS and ticket printer clocks) or
            // compares it with 28800/72000 (the Citaro's door chime by day). Handing out hours
            // made every clock read 00:00 and the day-time checks think it was night.
            SysVar::Time => self.clock.time as f32,
            SysVar::Day => self.clock.day_month().0 as f32,
            SysVar::Month => self.clock.day_month().1 as f32,
            SysVar::Year => self.clock.year as f32,
            SysVar::DayOfYear => self.clock.day_of_year as f32,
            SysVar::MouseX => self.mouse.0,
            SysVar::MouseY => self.mouse.1,
            SysVar::PrecipType => self.precip_type,
            SysVar::PrecipRate => self.precip_rate,
            SysVar::CollPosX => self.coll_pos[0],
            SysVar::CollPosY => self.coll_pos[1],
            SysVar::CollPosZ => self.coll_pos[2],
            // Read as often as the block likes: the stock collision block adds it to the
            // general damage and then again to the engine's, and a value gone after the
            // first read left the engine and the drivetrain whole after any crash.
            SysVar::CollEnergy => self.coll_energy,
            SysVar::WeatherTemperature => self.temperature,
            SysVar::WeatherAbsHum => self.abs_humidity,
            SysVar::WearLifespan => self.wear_lifespan,
            SysVar::AutoClutch => self.auto_clutch,
            SysVar::SunAlt => self.sun_alt,
            SysVar::WindSpd => self.wind.truncate().length() * 3.6,
            SysVar::WindDir => {
                let w = self.wind.truncate();
                if w.length_squared() < 1e-8 {
                    0.0
                } else {
                    w.x.atan2(w.y).to_degrees().rem_euclid(360.0)
                }
            }
            SysVar::DirectionalLight => self.sun_alt.to_radians().sin().clamp(0.0, 1.0),
        }
    }

    /// The callback `name` (script name `id`) is, found once per name: the one kept for
    /// `id` is taken when its name is `name` (a host's scripts keep their ids, but the check
    /// costs one comparison), else it is looked up by its lower-case name.
    fn callback_kind(&mut self, name: &str, id: NameId) -> Option<Cb> {
        let i = id as usize;
        if let Some(cb) = self
            .callback_ids
            .get(i)
            .and_then(|&k| Cb::ALL.get((k as usize).wrapping_sub(1)))
        {
            if cb.name().eq_ignore_ascii_case(name) {
                return Some(*cb);
            }
        }
        let cb = omsi_script::compile::with_lower(name, Cb::of)?;
        if i < 1 << 16 {
            if self.callback_ids.len() <= i {
                self.callback_ids.resize(i + 1, 0);
            }
            self.callback_ids[i] = cb as u8 + 1;
        }
        Some(cb)
    }

    /// Callbacks the scripts called that this host does not provide (lower case).
    pub fn unknown_callbacks(&self) -> &[String] {
        &self.unknown_callbacks
    }

    /// The font behind a `GetFontIndex` result; -1 (a missing font) draws nothing.
    fn font_atlas(&self, index: i32) -> Option<Arc<omsi_content::font::FontAtlas>> {
        usize::try_from(index)
            .ok()
            .and_then(|i| self.fonts.entries.get(i))
            .and_then(|f| f.1.clone())
    }

    fn terminus(&self, index: i32) -> Option<&omsi_vehicle::hof::Terminus> {
        self.hof
            .as_ref()
            .and_then(|h| h.termini.get(usize::try_from(index).ok()?))
    }

    fn arrival(&self, index: i32) -> Option<&Arrival> {
        self.arrivals.get(usize::try_from(index).ok()?)
    }

    fn bus_stop(&self, index: i32) -> Option<&omsi_vehicle::hof::BusStop> {
        self.hof
            .as_ref()
            .and_then(|h| h.bus_stops.get(usize::try_from(index).ok()?))
    }
}

/// A number a script hands a callback, as Omsi.exe takes it: rounded to the nearest
/// integer, a half to the even one (`fistp` under Delphi's control word; TRoadVehicleInst
/// 0x7d28c4 and TComplMapObjInst 0x7bb10c convert every argument with sub_404c7c), not cut
/// off - 1100.9999 out of float arithmetic is 1101.
fn arg_i32(v: f32) -> i32 {
    v.round_ties_even() as i32
}

/// The same as an index (a negative one names nothing).
fn arg_idx(v: f32) -> usize {
    usize::try_from(arg_i32(v)).unwrap_or(usize::MAX)
}

impl Host for VehicleHost {
    fn sys_var(&mut self, v: SysVar) -> f32 {
        self.read_sys_var(v)
    }

    /// `(S.S.x)`: OMSI writes through the system variable's pointer into the engine's
    /// own value (`TXPC_calcblock_var`). What the engine sets anew every frame (the frame
    /// time, the mouse, the weather, the sun) takes the write for the rest of this frame
    /// only; the clock keeps it - `time_written` hands a new time of day to the game - and so
    /// do the collision values and the switches.
    ///
    /// The wind is the weather's, refreshed from the map each frame, and the rigid body
    /// uses it for drag: a script storing to `wind_spd` or `wind_dir` must not change the
    /// wind its own bus feels. AI/LAN snapshots use `assign_sys_var`, which still applies
    /// the host's wind to its copies.
    fn set_sys_var(&mut self, v: SysVar, value: f32) {
        if matches!(v, SysVar::WindSpd | SysVar::WindDir) {
            return;
        }
        self.assign_sys_var(v, value);
    }

    fn callback(&mut self, name: &str, id: NameId, stacks: &mut Stacks, state: &mut State) {
        if !self.devices.is_empty()
            && let Some((name, n)) = name.split_once(omsi_script::compile::ADDED)
            && let Some(n) = n.parse::<usize>().ok().filter(|n| *n < self.devices.len())
        {
            std::mem::swap(&mut self.content_dir, &mut self.devices[n].0);
            self.first_texture = self.devices[n].1;
            self.callback(name, id, stacks, state);
            self.first_texture = 0;
            std::mem::swap(&mut self.content_dir, &mut self.devices[n].0);
            return;
        }
        let cb = self.callback_kind(name, id);
        if debug_text() && omsi_script::compile::with_lower(name, |l| l.starts_with("st")) {
            log::info!(
                "callback {name} stack {:?} strings {:?}",
                stacks.floats(),
                stacks.sst.last()
            );
        }
        match cb {
            // the fonts and the `[scripttexture]` drawing (see `draw`), and everything the scripts
            // ask of the depot, the timetable, the passengers and the radio (see `info`)
            Some(
                Cb::GetFontIndex
                | Cb::TextLength
                | Cb::StNewTex
                | Cb::StLock
                | Cb::StUnlock
                | Cb::StFilter
                | Cb::StSetColor
                | Cb::StDrawPixel
                | Cb::StDrawRect
                | Cb::StTextOut
                | Cb::StReadPixel
                | Cb::StGetR
                | Cb::StGetG
                | Cb::StGetB
                | Cb::StGetA
                | Cb::StCopyColor
                | Cb::StLoadTex,
            ) => self.draw_callback(cb, stacks),
            Some(
                cb_ext @ (Cb::GetMass
                | Cb::SetMass
                | Cb::SetDifflock
                | Cb::GetDifflock
                | Cb::RaycastEnvir
                | Cb::RaycastAi
                | Cb::SetDroppoint
                | Cb::GetDroppoint
                | Cb::GetReflection
                | Cb::SetReflection
                | Cb::GetHumanIdOnPathLink),
            ) => self.extended_callback(cb_ext, stacks),
            Some(_) => self.info_callback(cb, stacks, state),
            None => {
                // numeric callbacks default to 0; say once which one the host lacks
                if !omsi_script::compile::with_lower(name, |l| {
                    self.unknown_callbacks.iter().any(|n| n == l)
                }) {
                    log::warn!("script callback (M.V.{name}) is not provided; it reads 0");
                    self.unknown_callbacks.push(name.to_ascii_lowercase());
                }
                stacks.push(0.0);
            }
        }
    }

    fn sound_trigger_file(&mut self, name: &str, file: &str) {
        // Every name is passed on, `""` and `" "` too: Omsi.exe (0x74f2e8) plays the entry's
        // sound again with the file it has for `""`, and `" "` (the MB_C2 gearbox script's
        // "no sound" in neutral) frees the entry's buffer, stopping what it plays, see
        // `SoundSet::play_file_trigger`.
        if self.remote_sound_triggers {
            return;
        }
        let blank = !file.is_empty() && file.trim().is_empty();
        let repeat = if blank {
            !self.blank_file_sent.insert(name.to_ascii_lowercase())
        } else {
            if !file.is_empty() {
                self.blank_file_sent.remove(&name.to_ascii_lowercase());
            }
            false
        };
        if !repeat {
            self.record_network_sound(name, Some(file));
        }
        self.fired_file_triggers
            .push((name.to_string(), file.to_string()));
        self.file_triggers.count(name, file, self.clock.run_time);
    }
    fn sound_trigger(&mut self, name: &str, _id: NameId) {
        if self.remote_sound_triggers {
            return;
        }
        self.record_network_sound(name, None);
        self.fired_triggers.push(name.to_string());
    }
    fn sound_trigger_vars(&mut self, name: &str, id: NameId, vars: &[f32]) {
        if self.remote_sound_triggers {
            return;
        }
        let network_count = self.network_sound_triggers.len();
        self.sound_trigger(name, id);
        if self.network_sound_triggers.len() > network_count {
            if let Some((_, _, snapshot)) = self.network_sound_triggers.last_mut() {
                *snapshot = Some(vars.to_vec());
            }
        }
        // (asked in place; the lower-case name is made only for a trigger that is kept - a
        // copy was made for every trigger fired by a vehicle with such sounds)
        if !self.snapshot_triggers.is_empty()
            && omsi_script::compile::with_lower(name, |k| self.snapshot_triggers.contains(k))
        {
            self.fired_trigger_vars
                .push((name.to_ascii_lowercase(), vars.to_vec()));
        }
    }

    /// `$msg`: kept as the last few (OMSI shows the latest on its debug line; every
    /// AI bus says one per stop, and the list grew all session).
    fn message(&mut self, text: &str) {
        const KEEP: usize = 16;
        log::debug!("script message: {text}");
        if self.messages.len() >= KEEP {
            self.messages.remove(0);
        }
        self.messages.push(text.to_string());
        let now = self.clock.run_time;
        match self.last_message.as_mut() {
            // (a script saying the same every frame keeps one message, only its time moves)
            Some((said, at)) if said == text => *at = now,
            _ => self.last_message = Some((text.to_string(), now)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripttex::ScriptTexture;
    use omsi_script::{CompileInput, Vm, compile};

    /// Every callback is found by its name in any letter case, under any script name id,
    /// also when the id was another name's before; an unknown one is reported once.
    #[test]
    fn callbacks_are_found_by_name_under_any_id() {
        let mut host = VehicleHost::new(SimClock::default());
        for (k, cb) in Cb::ALL.iter().enumerate() {
            assert_eq!(cb.name(), cb.name().to_ascii_lowercase());
            assert_eq!(Cb::of(cb.name()), Some(*cb));
            let upper = cb.name().to_ascii_uppercase();
            for id in [k as NameId, 0, 3, 70_000] {
                assert_eq!(host.callback_kind(&upper, id), Some(*cb), "{upper} as {id}");
                assert_eq!(host.callback_kind(cb.name(), id), Some(*cb));
            }
        }
        assert_eq!(host.callback_kind("STDrawPixelX", 3), None);
        assert_eq!(host.callback_kind("STDrawPixel", 3), Some(Cb::StDrawPixel));
        let p = compile(&CompileInput::default());
        let mut state = State::new(&p);
        let mut stacks = Stacks::default();
        for _ in 0..3 {
            host.callback("No_Such_Callback", 5, &mut stacks, &mut state);
        }
        assert_eq!(host.unknown_callbacks(), ["no_such_callback".to_string()]);
        assert_eq!(stacks.floats()[..3], [0.0; 3]);
    }

    /// The latest `$msg` stays fresh for a while after the script last said it, also when
    /// it says the same every frame; another text takes its place at once.
    #[test]
    fn the_latest_message_is_fresh_for_a_while_after_it_was_said() {
        let mut host = VehicleHost::new(SimClock::default());
        assert_eq!(host.fresh_message(3.0), None);
        for _ in 0..100 {
            host.message("Retarder off");
            host.clock.advance(0.02);
        }
        assert_eq!(host.fresh_message(3.0), Some("Retarder off"));
        host.clock.advance(2.5);
        assert_eq!(host.fresh_message(3.0), Some("Retarder off"));
        host.clock.advance(1.0);
        assert_eq!(host.fresh_message(3.0), None);
        host.message("Kneeling");
        assert_eq!(host.fresh_message(3.0), Some("Kneeling"));
    }

    /// A trigger whose sounds read variables keeps them as they stand (by its lower-case
    /// name, whatever case the script writes); the others only fire.
    #[test]
    fn a_snapshot_trigger_keeps_the_variables() {
        let mut host = VehicleHost::new(SimClock::default());
        host.snapshot_triggers.insert("ev_door_open".to_string());
        host.sound_trigger_vars("EV_Door_Open", 0, &[1.0, 2.0]);
        host.sound_trigger_vars("ev_other", 1, &[3.0]);
        assert_eq!(host.fired_triggers, ["EV_Door_Open", "ev_other"]);
        assert_eq!(
            host.fired_trigger_vars,
            vec![("ev_door_open".to_string(), vec![1.0, 2.0])]
        );
    }

    #[test]
    fn network_sound_events_survive_audio_drains_and_mirrors_cannot_generate_them() {
        let mut h = VehicleHost::default();
        h.capture_sound_triggers = true;
        h.sound_trigger_vars("door", 0, &[5.0, 1.0]);
        h.sound_trigger_file("announcement", "../Announcements/stop.wav");
        h.sound_trigger_file("announcement", " ");
        h.fired_triggers.clear();
        h.fired_file_triggers.clear();
        assert_eq!(
            h.network_sound_triggers,
            vec![
                ("door".into(), None, Some(vec![5.0, 1.0])),
                (
                    "announcement".into(),
                    Some("../Announcements/stop.wav".into()),
                    None
                ),
                ("announcement".into(), Some(" ".into()), None),
            ]
        );
        h.network_sound_triggers.clear();
        h.remote_sound_triggers = true;
        h.snapshot_triggers.insert("door".into());
        h.sound_trigger_vars("door", 0, &[7.0]);
        h.sound_trigger_file("announcement", "stop.wav");
        assert!(h.fired_triggers.is_empty());
        assert!(h.fired_file_triggers.is_empty());
        assert!(h.fired_trigger_vars.is_empty());
        assert!(h.network_sound_triggers.is_empty());
    }

    /// `PrecipRate` reads the strength while nothing falls (Omsi.exe 0x6ff020); the glass
    /// and the dirt go by what falls.
    #[test]
    fn precip_rate_reads_the_strength_and_only_what_falls_wets() {
        let mut h = VehicleHost::new(Default::default());
        h.precip_type = 0.0;
        h.precip_rate = 0.125;
        assert_eq!(h.read_sys_var(SysVar::PrecipRate), 0.125);
        assert_eq!(h.falling_precip(), 0.0);
        h.precip_type = 2.0;
        assert_eq!(h.falling_precip(), 0.125);
    }

    #[test]
    fn wind_directional_light_and_orientation_macros_report_expected_values() {
        let mut h = VehicleHost::default();
        h.wind = glam::Vec3::new(10.0, 0.0, 0.0);
        h.sun_alt = 30.0;
        h.vehicle_angles = [0.1, -0.05, 1.5];
        h.road_gradient = 0.05;
        assert!((h.read_sys_var(SysVar::WindSpd) - 36.0).abs() < 1e-4);
        assert!((h.read_sys_var(SysVar::WindDir) - 90.0).abs() < 1e-4);
        assert!((h.read_sys_var(SysVar::DirectionalLight) - 0.5).abs() < 1e-4);

        let mut stacks = Stacks::default();
        let mut state = omsi_script::State::default();
        for (cb, expected) in [
            ("getroll", 0.1f32),
            ("getpitch", -0.05),
            ("getyaw", 1.5),
            ("getroadgradientangle", 0.05),
            ("getroadgradientpercent", 0.05f32.tan() * 100.0),
        ] {
            stacks.push(0.0);
            let id = omsi_script::NameId::default();
            omsi_script::Host::callback(&mut h, cb, id, &mut stacks, &mut state);
            let got = stacks.pop();
            assert!((got - expected).abs() < 1e-4, "{cb}: {got} != {expected}");
        }
    }

    #[test]
    fn applying_system_values_keeps_sun_altitude_and_wind_direction() {
        let mut host = VehicleHost::default();
        host.wind = glam::Vec3::new(10.0, 0.0, 3.0);
        host.sun_alt = -10.0;
        let values = host.system_values();
        host.apply_ai_system_values(&values);
        assert_eq!(host.sun_alt, -10.0);
        assert_eq!(host.system_values(), values);

        let mut ai = VehicleHost::default();
        ai.apply_ai_system_values(&values);
        assert_eq!(ai.sun_alt, -10.0);
        // Only horizontal wind is published as a system variable; the vertical component
        // stays local to each vehicle and is not part of the AI frame snapshot.
        assert!((ai.read_sys_var(SysVar::WindSpd) - 36.0).abs() < 1e-4);
        assert!((ai.read_sys_var(SysVar::WindDir) - 90.0).abs() < 1e-4);

        Host::set_sys_var(&mut ai, SysVar::DirectionalLight, 0.5);
        assert_eq!(ai.sun_alt, -10.0);

        // A script's store cannot alter the wind its own rigid body uses for drag, while the
        // authoritative snapshot above still applied it to this copy.
        Host::set_sys_var(&mut ai, SysVar::WindSpd, 3.6);
        Host::set_sys_var(&mut ai, SysVar::WindDir, 270.0);
        assert!((ai.read_sys_var(SysVar::WindSpd) - 36.0).abs() < 1e-4);
        assert!((ai.read_sys_var(SysVar::WindDir) - 90.0).abs() < 1e-4);
    }

    #[test]
    fn wind_direction_and_directional_light_are_published_in_system_values_order() {
        let mut h = VehicleHost::default();
        let values = h.system_values();
        assert_eq!(values.len(), SysVar::ALL.len());
        assert_eq!(values[SysVar::WindSpd as usize], 0.0);
        assert_eq!(values[SysVar::WindDir as usize], 0.0);
        assert_eq!(values[SysVar::DirectionalLight as usize], 0.0);

        h.wind = glam::Vec3::new(0.0, -10.0, 4.0);
        h.sun_alt = 90.0;
        let values = h.system_values();
        assert!((values[SysVar::WindSpd as usize] - 36.0).abs() < 1e-4);
        assert!((values[SysVar::WindDir as usize] - 180.0).abs() < 1e-4);
        assert!((values[SysVar::DirectionalLight as usize] - 1.0).abs() < 1e-4);
    }

    /// `"" (T.F.x)` fires the entry again with the file it has and `" " (T.F.x)` stops and
    /// frees it (0x74f2e8, 0x74fb3c): both reach the sound set, and another player's copy.
    #[test]
    fn empty_and_blank_file_triggers_are_passed_on() {
        let mut h = VehicleHost::default();
        h.capture_sound_triggers = true;
        h.sound_trigger_file("ann", "");
        h.sound_trigger_file("ann", " ");
        h.sound_trigger_file("ann", "  ");
        let want: Vec<(String, String)> = ["", " ", "  "]
            .map(|f| ("ann".to_string(), f.to_string()))
            .to_vec();
        assert_eq!(h.fired_file_triggers, want);
        assert_eq!(h.file_triggers.fired, 3);
        // (the second blank in a row changes nothing for the other players' copy)
        assert_eq!(h.network_sound_triggers.len(), 2);
    }

    /// A blank file said again (the MB_C2 gearbox in every frame in neutral) is sent to the
    /// other players once, until a file names a sound again; the local entry hears each.
    #[test]
    fn a_repeated_blank_file_trigger_is_sent_once() {
        let mut h = VehicleHost::default();
        h.capture_sound_triggers = true;
        for _ in 0..10 {
            h.sound_trigger_file("ev_nbs_on", " ");
        }
        h.sound_trigger_file("EV_NBS_ON", "");
        h.sound_trigger_file("ev_nbs_on", " ");
        h.sound_trigger_file("ev_nbs_on", "gear.wav");
        h.sound_trigger_file("ev_nbs_on", " ");
        let sent: Vec<Option<String>> = h
            .network_sound_triggers
            .iter()
            .map(|(_, f, _)| f.clone())
            .collect();
        let want = [" ", "", "gear.wav", " "].map(|f| Some(f.to_string()));
        assert_eq!(sent, want);
        assert_eq!(h.fired_file_triggers.len(), 14);
    }

    #[test]
    fn ai_globals_refresh_calendar_weather_and_leave_vehicle_collision_and_wear() {
        let mut world = VehicleHost::new(Default::default());
        world.clock.set_date(2024, 3, 1);
        world.clock.time = 23.0 * 3600.0;
        world.clock.run_time = 1234.0;
        world.temperature = -8.0;
        world.abs_humidity = 7.25;
        world.precip_type = 2.0;
        world.precip_rate = 0.8;
        world.sun_alt = -10.0;
        let mut ai = VehicleHost::new(Default::default());
        ai.coll_pos = [1.0, 2.0, 3.0];
        ai.coll_energy = 42.0;
        ai.mouse = (0.25, 0.5);
        ai.wear_lifespan = 123.0;
        ai.schedule_active = 1.0;
        ai.apply_ai_globals(&world.system_values());
        assert_eq!(
            (
                ai.clock.year,
                ai.clock.day_of_year,
                ai.clock.time,
                ai.clock.run_time
            ),
            (2024, 61, 23.0 * 3600.0, 1234.0)
        );
        assert_eq!(
            (
                ai.temperature,
                ai.abs_humidity,
                ai.precip_type,
                ai.precip_rate,
                ai.sun_alt
            ),
            (-8.0, 7.25, 2.0, 0.8, -10.0)
        );
        assert_eq!(
            (ai.coll_pos, ai.coll_energy, ai.mouse, ai.wear_lifespan),
            ([1.0, 2.0, 3.0], 42.0, (0.25, 0.5), 123.0)
        );
        assert!(ai.external_ai_clock);
        assert_eq!(ai.scratch().schedule_active, 1.0);
        assert_eq!(ai.scratch().system_values(), ai.system_values());
    }

    #[test]
    fn departure_wants_keep_the_stops_asked_most_recently() {
        let mut host = VehicleHost::new(SimClock::default());
        for i in 0..MAX_HTML_DEPARTURE_STOPS + 3 {
            host.want_departures(format!("stop {i}"));
        }
        assert_eq!(host.html_departure_wants.len(), MAX_HTML_DEPARTURE_STOPS);
        assert_eq!(
            host.html_departure_wants.first().map(String::as_str),
            Some("stop 3")
        );
        assert_eq!(
            host.html_departure_wants.last().map(String::as_str),
            Some("stop 10")
        );
        // asked again: moves to the back and nothing is pushed out
        host.want_departures("stop 3".to_string());
        assert_eq!(host.html_departure_wants.len(), MAX_HTML_DEPARTURE_STOPS);
        assert_eq!(
            host.html_departure_wants.last().map(String::as_str),
            Some("stop 3")
        );
        assert_eq!(
            host.html_departure_wants.first().map(String::as_str),
            Some("stop 4")
        );
    }

    /// A callback's argument is rounded, as Omsi.exe's `fistp` does: 1100.9999 out of the
    /// script's arithmetic names terminus 1101, not 1100.
    #[test]
    fn callback_arguments_are_rounded() {
        let p = compile(&CompileInput::default());
        let mut state = State::new(&p);
        let mut host = VehicleHost::new(SimClock::default());
        let terminus = |code: i32, name: &str| omsi_vehicle::hof::Terminus {
            code,
            strings: vec![name.to_string()],
            ..Default::default()
        };
        host.hof = Some(Arc::new(Hof {
            termini: vec![terminus(1100, "A"), terminus(1101, "B")],
            ..Default::default()
        }));
        let mut stacks = Stacks::default();
        stacks.push(1100.9999);
        host.callback("GetTerminusIndex", 0, &mut stacks, &mut state);
        assert_eq!(stacks.pop(), 1.0);
        // index 0.9999, string 0: the second terminus' first string
        stacks.push(0.9999);
        stacks.push(0.0);
        host.callback("GetTerminusString", 0, &mut stacks, &mut state);
        assert_eq!(stacks.pop_str(), "B");
        // a half goes to the even number, as under Delphi's control word
        assert_eq!(
            (arg_i32(0.5), arg_i32(1.5), arg_i32(2.5), arg_i32(-0.5)),
            (0, 2, 2, 0)
        );
        assert_eq!(arg_idx(-1.0), usize::MAX);
    }

    #[test]
    fn remote_script_texture_callbacks_consume_arguments_without_drawing() {
        let p = compile(&CompileInput::default());
        let mut state = State::new(&p);
        let mut host = VehicleHost::new(SimClock::default());
        host.remote_script_textures = true;
        let mut texture = ScriptTexture::new(2, 1);
        texture.apply_network(2, 1, false, &[1, 2, 3, 4, 5, 6, 7, 8]);
        host.script_textures.push(texture);
        for (name, args) in [
            ("STNewTex", vec![0.0]),
            ("STLock", vec![0.0]),
            ("STUnlock", vec![0.0]),
            ("STFilter", vec![0.0]),
            ("STSetColor", vec![0.0, 255.0, 255.0, 255.0, 255.0]),
            ("STDrawPixel", vec![0.0, 0.0, 0.0]),
            ("STDrawRect", vec![0.0, 0.0, 0.0, 1.0, 0.0]),
        ] {
            let mut stacks = Stacks::default();
            for arg in args {
                stacks.push(arg);
            }
            host.callback(name, 0, &mut stacks, &mut state);
            assert_eq!(
                stacks.floats(),
                [0.0; 8],
                "{name} must still consume its arguments"
            );
        }
        let mut stacks = Stacks::default();
        stacks.push_str("missing.png".into());
        stacks.push(0.0);
        host.callback("STLoadTex", 0, &mut stacks, &mut state);
        for arg in [0.0, 1.0, 1.0, 0.0, 2.0, 3.0] {
            stacks.push(arg);
        }
        stacks.push_str("local text must not be drawn".into());
        host.callback("STTextOut", 0, &mut stacks, &mut state);
        assert_eq!(stacks.floats(), [0.0; 8]);
        assert!(stacks.sst.iter().all(String::is_empty));
        let texture = &host.script_textures[0];
        assert_eq!(texture.rgba, [1, 2, 3, 4, 5, 6, 7, 8]);
        assert!(!texture.locked);
        assert!(!texture.mipmaps);
        assert_eq!(texture.color, [255; 4]);
        // Reading the owner's pixels is still useful for scripts; it only selects a
        // local read colour and cannot change the replicated image.
        for arg in [0.0, 1.0, 0.0] {
            stacks.push(arg);
        }
        host.callback("STReadPixel", 0, &mut stacks, &mut state);
        stacks.push(0.0);
        host.callback("STGetA", 0, &mut stacks, &mut state);
        assert_eq!(stacks.pop(), 8.0);
        assert_eq!(host.script_textures[0].rgba, [1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn the_radio_callbacks_give_the_station_and_its_song() {
        let p = compile(&CompileInput::default());
        let mut state = State::new(&p);
        let mut host = VehicleHost::new(SimClock::default());
        let mut stacks = Stacks::default();
        host.callback("GetRadioName", 0, &mut stacks, &mut state);
        assert_eq!(stacks.pop_str(), "", "the radio off");
        host.radio_name = "radioeins".into();
        host.radio_song = "Artist - Title".into();
        host.callback("GetRadioName", 0, &mut stacks, &mut state);
        host.callback("getradiosong", 0, &mut stacks, &mut state);
        assert_eq!(stacks.pop_str(), "Artist - Title");
        assert_eq!(stacks.pop_str(), "radioeins");
    }

    #[test]
    fn script_texture_colour_is_kept_per_texture() {
        let p = compile(&CompileInput::default());
        let mut state = State::new(&p);
        let mut host = VehicleHost::new(SimClock::default());
        host.script_textures.push(ScriptTexture::new(2, 1));
        host.script_textures.push(ScriptTexture::new(2, 1));
        host.script_textures[0].put(1, 0, [12, 34, 56, 78]);
        host.script_textures[1].color = [1, 2, 3, 255];
        let mut stacks = Stacks::default();

        // RHLib reads a source pixel, then asks its target texture whether its
        // previously selected drawing colour is transparent.
        stacks.push(0.0);
        stacks.push(1.0);
        stacks.push(0.0);
        host.callback("STReadPixel", 0, &mut stacks, &mut state);

        stacks.push(0.0);
        host.callback("STGetA", 0, &mut stacks, &mut state);
        assert_eq!(stacks.pop(), 78.0);
        stacks.push(1.0);
        host.callback("STGetA", 0, &mut stacks, &mut state);
        assert_eq!(stacks.pop(), 255.0);
    }

    #[test]
    fn stfilter_marks_a_script_texture_for_mipmaps() {
        let dir =
            std::env::temp_dir().join(format!("omsi_host_stfilter_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("matrix.osc");
        std::fs::write(
            &script,
            "{trigger:matrix_refresh}\n0 (M.V.STLock)\n0 (M.V.STUnlock)\n0 (M.V.STFilter)\n{end}\n",
        )
        .unwrap();
        let p = compile(&CompileInput {
            scripts: vec![script],
            ..Default::default()
        });
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        let mut host = VehicleHost::new(SimClock::default());
        host.script_textures.push(ScriptTexture::new(32, 16));
        host.script_textures[0].dirty = false;
        let mut st = State::new(&p);
        let mut vm = Vm::new();

        assert!(vm.run_trigger(&p, "matrix_refresh", &mut st, &mut host));
        assert!(!host.script_textures[0].locked);
        assert!(host.script_textures[0].mipmaps);
        assert!(host.script_textures[0].dirty);
    }

    #[test]
    fn atron_unlock_filter_relock_publishes_the_released_image() {
        let dir = std::env::temp_dir().join(format!("omsi_host_atron_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("atron.osc");
        std::fs::write(
            &script,
            "{trigger:draw}\n0 (M.V.STLock)\n0 255 255 255 255 (M.V.STSetColor)\n0 1 1 (M.V.STDrawPixel)\n0 (M.V.STUnlock)\n0 (M.V.STFilter)\n0 (M.V.STLock)\n0 2 1 (M.V.STDrawPixel)\n{end}\n{trigger:publish}\n0 (M.V.STUnlock)\n0 (M.V.STFilter)\n0 (M.V.STLock)\n{end}\n",
        ).unwrap();
        let p = compile(&CompileInput {
            scripts: vec![script],
            ..Default::default()
        });
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        let mut host = VehicleHost::new(SimClock::default());
        host.script_textures.push(ScriptTexture::new(4, 2));
        let mut state = State::new(&p);
        let mut vm = Vm::new();
        assert!(vm.run_trigger(&p, "draw", &mut state, &mut host));
        let t = &mut host.script_textures[0];
        assert!(t.locked);
        assert!(t.mipmaps);
        let first = t
            .take_upload()
            .expect("STUnlock must survive STLock in the same frame");
        assert_eq!(&first[20..24], &[255; 4]);
        assert_eq!(
            &first[24..28],
            &[0; 4],
            "edits after relocking wait for the next unlock"
        );
        assert!(t.take_upload().is_none());
        assert!(vm.run_trigger(&p, "publish", &mut state, &mut host));
        let second = host.script_textures[0].take_upload().unwrap();
        assert_eq!(&second[24..28], &[255; 4]);
        assert!(vm.run_trigger(&p, "publish", &mut state, &mut host));
        assert!(
            host.script_textures[0].take_upload().is_none(),
            "filtering unchanged pixels needs no new upload"
        );
    }

    #[test]
    fn atron_arrival_check_does_not_clear_sales_text_without_a_timetable() {
        let dir = std::env::temp_dir().join(format!(
            "omsi_host_atron_arrival_test_{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("arrival.osc");
        std::fs::write(&script, "{trigger:check}\n(M.V.GetTTBusstopIndex) 1 - -1 >=\n{if}\n0 (M.V.STNewTex)\n{endif}\n{end}\n").unwrap();
        let p = compile(&CompileInput {
            scripts: vec![script],
            ..Default::default()
        });
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        let mut host = VehicleHost::new(SimClock::default());
        host.script_textures.push(ScriptTexture::new(1, 1));
        host.script_textures[0].put(0, 0, [255; 4]);
        let mut state = State::new(&p);
        let mut vm = Vm::new();
        assert!(vm.run_trigger(&p, "check", &mut state, &mut host));
        assert_eq!(host.script_textures[0].rgba, vec![255; 4]);
        // The first stop of an actual timetable still reports an arrival.
        host.tt_stops.push(("First stop".into(), 0.0, 0.0));
        assert!(vm.run_trigger(&p, "check", &mut state, &mut host));
        assert_eq!(host.script_textures[0].rgba, vec![0; 4]);
        host.script_textures[0].put(0, 0, [255; 4]);
        host.tt_stops.clear();
        assert!(vm.run_trigger(&p, "check", &mut state, &mut host));
        assert_eq!(host.script_textures[0].rgba, vec![255; 4]);
    }

    /// The engine part of the stock SD200/SD202/NL202 collision block: a rear hit low down
    /// damages the engine, one at the front only the general account.
    #[test]
    fn a_collision_block_reads_the_energy_twice() {
        let dir = std::env::temp_dir().join(format!("omsi_host_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("collision.osc");
        std::fs::write(
            &script,
            "{trigger:collision}\n(L.L.collision_energy) (L.S.coll_energy) + (S.L.collision_energy)\n(L.S.coll_pos_y) -4.70 <\n(L.S.coll_pos_z) 1.10 < &&\n{if}\n(L.L.collision_energy_eng) (L.S.coll_energy) + (S.L.collision_energy_eng)\n{endif}\n{end}\n",
        )
            .unwrap();
        let vars = dir.join("vars.txt");
        std::fs::write(&vars, "collision_energy\ncollision_energy_eng\n").unwrap();
        let p = compile(&CompileInput {
            varlists: vec![vars],
            scripts: vec![script],
            ..Default::default()
        });
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        let mut host = VehicleHost::new(SimClock::default());
        let mut st = State::new(&p);
        let mut vm = Vm::new();
        host.coll_pos = [-1.23, -5.73, 0.90];
        host.coll_energy = 115.5;
        assert!(vm.run_trigger(&p, "collision", &mut st, &mut host));
        host.coll_pos = [1.23, 5.62, 0.88];
        host.coll_energy = 20.0;
        vm.run_trigger(&p, "collision", &mut st, &mut host);
        assert_eq!(st.get(p.var("collision_energy").unwrap()), 135.5);
        assert_eq!(st.get(p.var("collision_energy_eng").unwrap()), 115.5);
    }

    #[test]
    fn drop_triggers_since_filters_only_new_matching_triggers() {
        let mut h = VehicleHost::default();
        h.capture_sound_triggers = true;
        h.snapshot_triggers
            .insert("ev_lights_blinker_sw_off".into());
        h.sound_trigger_vars("ev_lights_blinker_sw_off", 0, &[1.0]);
        let mark = h.trigger_mark();
        h.sound_trigger_vars("ev_lights_blinker_sw_off", 1, &[0.0]);
        h.sound_trigger_vars("ev_lights_blinker_off", 2, &[0.0]);
        h.sound_trigger_file("ev_blinker_aus", "click.wav");
        h.sound_trigger_file("ev_door", "door.wav");
        h.drop_triggers_since(mark, |n| {
            n == "ev_lights_blinker_sw_off" || n == "ev_blinker_aus"
        });
        assert_eq!(
            h.fired_triggers,
            ["ev_lights_blinker_sw_off", "ev_lights_blinker_off"]
        );
        assert_eq!(
            h.fired_trigger_vars,
            vec![("ev_lights_blinker_sw_off".into(), vec![1.0])]
        );
        let network: Vec<&str> = h
            .network_sound_triggers
            .iter()
            .map(|t| t.0.as_str())
            .collect();
        assert_eq!(
            network,
            [
                "ev_lights_blinker_sw_off",
                "ev_lights_blinker_off",
                "ev_door"
            ]
        );
        assert_eq!(
            h.fired_file_triggers,
            vec![("ev_door".into(), "door.wav".into())]
        );
    }

    /// An announcement of the game is heard here and by the others in the bus, once, and is not
    /// taken for the bus's own voice.
    #[test]
    fn an_announcement_of_the_game_is_heard_by_everybody_and_not_the_bus_s_own() {
        let mut h = VehicleHost::default();
        h.capture_sound_triggers = true;
        h.announce("..\\..\\Announcements\\Depot\\Markt.wav");
        assert_eq!(h.fired_file_triggers.len(), 1);
        let sent = &h.network_sound_triggers;
        assert_eq!(sent.len(), 1);
        assert_eq!(
            sent[0].1.as_deref(),
            Some("..\\..\\Announcements\\Depot\\Markt.wav")
        );
        assert_eq!(h.file_triggers.announcements, 0);
    }
}

fn debug_text() -> bool {
    omsi_cfg::flags::OMSI_DEBUG_TEXT.is_set()
}
