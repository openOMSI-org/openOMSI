//! The steps of a frame that the window (`App::frame`) and the offscreen run
//! (`run_offscreen`) both take. Each one takes what it works on rather than the `App`, so
//! that the offscreen run can call it with its own locals. The offscreen run takes them as
//! the window does (its clock goes on, the settings count); the parameters left say what
//! only one of them has (a pause, LAN players, plugins).

pub(crate) use super::surroundings::{any_dusty_tyre, offscreen_spray_work};
use super::*;
use crate::view_sync::people::PeopleView;
use crate::view_sync::traffic::TrafficView;
use omsi_sim::collision::Obb;
use omsi_sim::people::model::SaleEvent;
use omsi_sim::vehicle::Sensed;

/// The vehicles the AI traffic must see besides its own: the other LAN players' buses, the
/// player's own and the ones the player placed - and, unless the game is paused, the
/// traffic's step itself with the player's priority, blinker, switches and signals.
/// `player_rail`: the player's place on a rail line for the signals. Returns the seconds
/// spent handing the points and signals to the world (OMSI_PROFILE: they wait for the
/// scenery objects' lock).
#[allow(clippy::too_many_arguments)]
pub(crate) fn traffic_tick(
    t: &mut traffic::Traffic,
    world: &World,
    scenery: &mut omsi_sim::scenery::SceneryState,
    dt: f32,
    paused: bool,
    player: Option<&Player>,
    duty: Option<&schedule::PlayerDuty>,
    remotes: &lan::LanGame,
    placed: &[Player],
    player_rail: Option<(usize, bool)>,
) -> f64 {
    t.others = lan_outlines(remotes);
    note_horns(&mut t.horns, player, remotes);
    t.others.extend(own_outlines(player, placed));
    t.other_blinkers = outline_indicators(remotes, player, placed);
    if !paused {
        // A duty includes the wait for departure. In free drive the doors
        // and the stop together distinguish boarding from a blocked road.
        t.player_at_stop = player.is_some_and(|p| {
            let v = &p.vehicle;
            v.physics.speed.abs() < 0.3
                && (duty.is_some_and(|d| d.at_stop())
                    || (schedule::PlayerDuty::doors_open(v)
                        && world
                            .data
                            .peek()
                            .lists
                            .bus_stops
                            .iter()
                            .any(|(_, pos, _, _)| {
                                v.position.distance(*pos) < omsi_sim::timetable_run::AT_STOP
                            })))
        });
        t.player_priority = player
            .and_then(|p| p.vehicle.var("TrafficPriority"))
            .is_some_and(|v| v > 0.5);
        // (a LAN player's emergency vehicle: its scripts' variables come over the network,
        // `omsi_net::vars`, for a copy of the same vehicle files)
        t.other_priority = remotes
            .remotes
            .iter()
            .filter(|(_, r)| r.vehicle().var("TrafficPriority").is_some_and(|v| v > 0.5))
            .map(|(id, _)| *id)
            .collect();
        t.player_blinker = player.map(|p| lan::indicator(&p.vehicle)).unwrap_or(0);
        if let Some(p) = player {
            t.player_asker = omsi_sim::traffic::Asker::of(&p.vehicle, true, true);
        }
        t.note_high_beam(
            player
                .and_then(|p| p.vehicle.var("lights_fern"))
                .is_some_and(|v| v > 0.5),
            dt,
        );
        // (the cars it let go thank it with their hazards, #3437)
        t.note_thanks(dt);
        // (the lanes under the player's rear sections keep their lights asked, #3248)
        t.player_tail = player
            .map(|p| {
                let rear = omsi_sim::ai_traffic::model::extents(&p.vehicle.ty, 12.0).1;
                omsi_sim::ai_traffic::lights::tail_parts(&p.vehicle, rear)
            })
            .unwrap_or_default();
        // (the player's tram or train asks the lights on the rails ahead)
        t.player_rail = player.and_then(|p| {
            let r = p.rail.as_ref()?;
            Some(omsi_sim::ai_traffic::model::PlayerRail {
                lane: r.lane,
                s: r.s,
                along: r.along,
                train: omsi_sim::ai_traffic::model::is_train(&p.vehicle.ty.def),
            })
        });
        t.tick(dt, player.map(|p| player_outline(p)));
        let t0 = Instant::now();
        // the signals first: the switches that a clear signal locks read them
        let aspects = t.signal_aspects(&world.signal_routes, player_rail);
        if !t.switch_board.configured {
            t.switch_board.configure(switch_rules(&world.transit));
        }
        let requests = t.switch_requests();
        let requests = if world.transit.switches.list.is_empty() {
            requests
        } else {
            let occupied = t.rail_occupied_pieces();
            t.switch_board.decide(dt, &requests, &occupied, &aspects)
        };
        world.set_switches(scenery, &requests);
        world.set_signals(scenery, &aspects);
        return t0.elapsed().as_secs_f64();
    }
    0.0
}

/// The blind spot the traffic sees around the player's bus, written into the bus's scripts
/// (#2090): `BSM_Left`, `BSM_Right` and `BSM_Rear` turn 1 while there is a car beside or
/// behind, and their `_Dist` give the gap in metres. Measured from the AI traffic's own
/// bodies (`omsi_sim::ai_traffic::blind_spot`), so it costs one pass over the cars near the
/// bus. A vehicle whose `[varlist]` declares none of the six is left exactly as it was.
pub(crate) fn blind_spot(t: &traffic::Traffic, player: Option<&mut Player>) {
    let Some(p) = player else { return };
    let spot = t.sim.blind_spot(player_outline(p));
    p.vehicle.apply_blind_spot(spot);
}

/// The sensors the bus's scripts place (`BSM_Sensor1` to `BSM_Sensor8`).
pub(crate) fn placed_sensors(t: &traffic::Traffic, world: &World, player: Option<&mut Player>) {
    let Some(p) = player else { return };
    let Some(mut sensors) = p.vehicle.placed_sensors() else {
        return;
    };
    if let Some(area) = sensors.area() {
        let v = &p.vehicle;
        for o in world.data.peek().lists.collision.obstacles_near(&area) {
            if o.id < 0 || !v.knocked.contains(&o.id) {
                sensors.see(&o, Sensed::Object);
            }
        }
        for o in t
            .sim
            .ai_boxes(area.center.extend(v.position.z), area.radius() + 30.0)
        {
            sensors.see(&o, Sensed::Vehicle);
        }
        for (id, (at, heading, half_length, half_width, _)) in &t.others {
            if *id < crate::traffic_link::OWN_SECTIONS {
                let bb = [half_width * 2.0, half_length * 2.0, 3.0, 0.0, 0.0, 1.5];
                sensors.see(&Obb::from_box(bb, *at, *heading), Sensed::Vehicle);
            }
        }
        for (at, _, _) in &t.people {
            let body = Obb {
                z1: at.z + 1.7,
                ..Obb::point(*at, 0.25)
            };
            sensors.see(&body, Sensed::Person);
        }
    }
    p.vehicle.apply_placed_sensors(&sensors);
}

pub(crate) fn script_traffic_queries(t: &traffic::Traffic, player: Option<&mut Player>) {
    let Some(p) = player else { return };
    if p.vehicle.wants_path_info() {
        let info = t
            .sim
            .path_info(p.vehicle.position, p.vehicle.body_heading());
        p.vehicle.apply_path_info(info);
    }
    if p.vehicle.wants_raycast_ai() {
        p.vehicle.host.extended.ai_boxes = t.sim.ai_boxes_near(
            p.vehicle.position,
            omsi_sim::host::extended::MAX_RAYCAST_RANGE,
        );
    }
}

/// The AI vehicles round the player's bus that it collides with (none with `collide` off:
/// the options' [no_collision_vehToVeh], the bus drives through the traffic).
pub(crate) fn traffic_boxes(t: &traffic::Traffic, player: Option<&mut Player>, collide: bool) {
    if let Some(p) = player {
        p.vehicle.dynamic_boxes = if collide {
            t.boxes(p.vehicle.position, 80.0)
        } else {
            Vec::new()
        };
    }
}

/// The player's hits on moving AI vehicles in its last step, handed to those cars (their
/// recoil, their collision scripts, their dents).
pub(crate) fn deliver_player_impacts(p: &mut Player, traffic: Option<&mut traffic::Traffic>) {
    let impacts = p.vehicle.take_dynamic_impacts();
    if let (false, Some(t)) = (impacts.is_empty(), traffic) {
        t.player_impacts(impacts);
    }
}

/// Supply date, game time and weather before either spawning or running AI scripts.
pub(crate) fn set_ai_environment(
    t: &mut traffic::Traffic,
    clock: &omsi_sim::SimClock,
    daylight: omsi_sim::Daylight,
    weather: Option<&omsi_content::weather::Weather>,
    wetness: f32,
    paused: bool,
    auto_clutch: bool,
) {
    let mut host = omsi_sim::VehicleHost::new(clock.clone());
    host.sun_alt = daylight.altitude_deg;
    host.clock.paused = paused;
    host.auto_clutch = if auto_clutch { 1.0 } else { 0.0 };
    if let Some(w) = weather {
        host.precip_type = precip_of(w).0 as f32;
        host.precip_rate = omsi_weather::conditions::precip_strength(w);
        host.temperature = w.temp.0;
        host.abs_humidity = w.temp.1;
        host.wind = crate::rain::weather_wind(w);
        host.street_cond = crate::weather_setup::street_condition(w, wetness);
        host.snow_on_road = crate::weather_setup::snow_on_road(w);
        host.standing_water = crate::weather_setup::standing_water(wetness);
    }
    t.wet = precipitating(weather);
    t.set_script_environment(&host, weather.map_or(f32::INFINITY, |w| w.fog.0));
}

pub(crate) fn precipitating(weather: Option<&omsi_content::weather::Weather>) -> bool {
    weather.is_some_and(|w| precip_of(w).1 > 0.0)
}

/// The AI's lights (and a bus's saloon lamps, which its scripts switch with them): on while
/// Omsi.exe's daylight sum under the weather is below 0.75 (0x7d9128), before the street
/// lamps (0.6) - and so by day under an overcast deck, in fog, rain or snow.
pub(crate) fn set_ai_daylight(t: &mut traffic::Traffic, daylight: omsi_sim::Daylight) {
    t.night = daylight.daylight_sum < 0.75;
    t.daylight = Some(daylight);
}

/// No timetable vehicle is put into the player's bus or a LAN player's.
pub(crate) fn set_keep_clear(
    t: &mut traffic::Traffic,
    player: Option<&Player>,
    remotes: &lan::LanGame,
) {
    t.keep_clear = player
        .map(|p| traffic::vehicle_bodies(&p.vehicle))
        .unwrap_or_default();
    t.keep_clear.extend(
        remotes
            .remotes
            .values()
            .flat_map(|r| traffic::vehicle_bodies(r.vehicle())),
    );
}

/// The timetable puts out its departures: at the start (`first`) every trip still under way
/// and those that left within the last 20 minutes, then those of the next moments.
pub(crate) fn schedule_tick(
    s: &mut schedule::Schedule,
    world: &World,
    t: &mut traffic::Traffic,
    view: &mut TrafficView,
    r: &Renderer,
    scene: &mut Scene,
    first: bool,
) {
    let window = if first { 20.0 * 60.0 } else { 2.5 };
    s.tick(world, t, view, r, scene, t.day_time, window);
}

/// The street lamps (`lamps`: switched to the daylight's state) and the lit windows of the
/// houses by their [NightMapMode] timetable (`night_modes`).
pub(crate) fn world_lamps(
    w: &World,
    r: &Renderer,
    scene: &mut Scene,
    clock: &omsi_sim::SimClock,
    daylight: &omsi_sim::Daylight,
    lamps: bool,
    night_modes: bool,
) {
    if lamps {
        w.set_lamps(r, scene, daylight.lamps_on);
    }
    if night_modes {
        w.update_night_modes(r, scene, clock, daylight.daylight_sum);
    }
}

/// Today for the traffic (#2206): a public holiday (it drives as on a Sunday, day 8 of
/// `extended_trafficdens.txt`) and school holidays, from the map's `Holidays.txt`.
pub(crate) fn traffic_day(t: &mut traffic::Traffic, world: &World, clock: &omsi_sim::SimClock) {
    let k = world.day_kind(clock);
    t.holidays = (k.holiday, k.school_holiday);
}

/// How many people the map wants about at this time of day, with the passengers setting
/// (OMSI's `AIPassFactor`, in per cent), and how late the player's duty runs (the
/// passengers waiting at its stops grow impatient). A map's `extended_trafficdens.txt`
/// (#2206) may give the passengers a curve by day of the week and holidays.
pub(crate) fn humans_by_hour(
    h: &mut humans::Humans,
    world: &World,
    clock: &omsi_sim::SimClock,
    pax_density: f32,
    duty: Option<&schedule::PlayerDuty>,
) {
    let time = clock.time;
    let hour = (time / 3600.0) as f32;
    let k = world.day_kind(clock);
    let extended = world.extended_density().and_then(|e| {
        let pax = e.passenger.as_ref()?;
        let day = omsi_map::extended_dens::day_number(clock.weekday(), k.holiday);
        pax.density(day, k.school_holiday, hour)
    });
    (h.events.date, h.events.weekday) = (clock.date_code(), clock.weekday());
    h.events.scale = pax_density;
    h.school.day = clock.weekday() < 5 && !k.holiday && !k.school_holiday;
    h.school.date = Some((clock.year, clock.day_of_year));
    h.today = Default::default();
    if extended.is_none() {
        h.today = omsi_sim::day_shape::Today {
            weekday: clock.weekday(),
            holiday: k.holiday,
            school_holiday: k.school_holiday,
        };
    }
    let by_hour = extended.unwrap_or_else(|| world.global.passenger_density(hour));
    h.density = by_hour * pax_density;
    h.time_of_day = time;
    h.delay = duty.map(|d| d.delay(time)).unwrap_or(0.0);
}

/// What the bus's scripts are told of the surroundings: the light around it, the sun's
/// height and the weather (`wetness`: the roads').
pub(crate) fn tell_surroundings(
    p: &mut Player,
    world: Option<&World>,
    daylight: &omsi_sim::Daylight,
    weather: Option<&omsi_content::weather::Weather>,
    wetness: f32,
) {
    let lm = world.and_then(|w| w.light_map_light_at(p.vehicle.position));
    p.vehicle
        .set_var("Envir_Brightness", daylight.envir_brightness(lm));
    p.vehicle.host.sun_alt = daylight.altitude_deg;
    if let Some(w) = weather {
        apply_weather(&mut p.vehicle, w, wetness);
    }
}

/// The people's counts in the personnel file and the pedestrians the bus knocked down
/// (none with `collide` off: the options' [no_collision_pedastrians]).
pub(crate) fn people_in_career(
    career: &mut career::Career,
    h: &mut humans::Humans,
    p: &Player,
    collide: bool,
) -> u32 {
    career_from_humans(career, h);
    let hurt = if collide { h.run_over(&p.vehicle) } else { 0 };
    if hurt > 0 {
        career.knocked_down(hurt as i32);
    }
    hurt
}

/// The bus's own variables of the people aboard and the duty, the personnel file's step
/// (`tick`: unless paused or the session was written) and a crash in it: its energy (J,
/// 0: none).
pub(crate) fn career_step(
    career: &mut career::Career,
    p: &mut Player,
    riders: usize,
    on_duty: bool,
    dt: f32,
    tick: bool,
) -> f32 {
    // the engine's own variables of the bus (see `update_engine_vars`)
    p.vehicle.host.humans_count = riders as f32;
    p.vehicle.host.schedule_active = if on_duty { 1.0 } else { 0.0 };
    let crash = std::mem::take(&mut p.vehicle.last_crash);
    if tick {
        career.tick(dt, &p.vehicle, riders);
    }
    if crash > 0.0 && !p.vehicle.blameless() {
        career.crashed(crash, p.vehicle.physics.velocity_kmh() / 3.6);
    }
    crash
}

/// The people aboard the player's bus as part of its weight (the `passenger_mass` setting,
/// #4014): each rider where they are, by the bus's sections. Off, a bus that carried some
/// sheds them once and stays as its file makes it.
pub(crate) fn passenger_load_step(
    p: &mut Player,
    humans: Option<&omsi_sim::people::PeopleSim>,
    weight: omsi_sim::people::PassengerWeight,
) {
    if !weight.on() {
        if p.vehicle.passenger_load_kg() > 0.0 {
            p.vehicle.set_passenger_load(&[]);
        }
        return;
    }
    let loads = humans
        .map(|h| h.player_loads(1 + p.vehicle.trailers.len(), weight))
        .unwrap_or_default();
    p.vehicle.set_passenger_load(&loads);
}

/// The cabin air of the player's bus and the condensation on its glass, `dt` on.
pub(crate) fn cabin_air_step(
    cabin: &mut crate::condensation::CabinAir,
    dt: f32,
    p: &Player,
    weather: &omsi_content::weather::Weather,
    humans: Option<&humans::Humans>,
) {
    let (riders, doors) = humans
        .map(|h| {
            (
                h.riding(),
                crate::condensation::open_doors(&h.cabin_doors(crate::humans::BusId::Player)),
            )
        })
        .unwrap_or((0, 0));
    let ci = crate::condensation::inputs_for(&p.vehicle, weather, riders, doors);
    cabin.step(dt, &ci);
}

/// The [wind] at the height of the tyres' spray (m/s, world) in the lee of the street: the
/// weather's air (`rain::weather_wind`, blowing from its direction), slowed.
pub(crate) fn spray_wind(weather: &omsi_content::weather::Weather) -> Vec3 {
    crate::rain::weather_wind(weather) * puddles::GROUND_WIND
}

/// The people's step, and what it means for the buses: the validators used (the bus's
/// `ev_Stamper` sound), who wants to get off or on at the stops, the boarding the AI buses
/// wait for. Whether the player's bus took a ticket (see `Humans::tick`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn tick_humans(
    h: &mut humans::Humans,
    view: &mut PeopleView,
    dt: f32,
    world: &World,
    player: Option<&mut Player>,
    traffic: Option<&mut traffic::Traffic>,
    r: &Renderer,
    scene: &mut Scene,
) -> bool {
    let started = Instant::now();
    // (what the step reads of the player's bus, read off it now: see `PlayerBusView`)
    let bus = player.as_deref().map(|p| h.player_bus_view(&p.vehicle));
    let took = h.tick(dt, world, bus.as_ref(), traffic.as_deref());
    humans_after_step(h, view, dt, world, player, traffic, r, scene, started);
    took
}

/// Keep all pedestrians in the current outside weather, including on the sim-thread path.
pub(crate) fn set_human_clothing_conditions(
    h: &mut humans::Humans,
    world: &World,
    clock: &omsi_sim::SimClock,
    weather: Option<&omsi_content::weather::Weather>,
) {
    let (temp, rain) = weather.map_or((20.0, false), |weather| {
        let (kind, rate) = omsi_weather::conditions::precip_of(weather);
        (weather.temp.0, kind == 1 && rate > 0.0)
    });
    let season = world.global.season_kind(clock.day_of_year);
    let winter = omsi_map::global::Season::folder(season)
        .is_some_and(|folder| folder.eq_ignore_ascii_case("winter"));
    // (the margin only once real conditions are known: the default before them is no reading)
    let conditions = if h.clothing_known {
        omsi_sim::human::ClothingConditions::after(h.clothing_conditions, temp, rain, winter)
    } else {
        omsi_sim::human::ClothingConditions::new(temp, rain, winter)
    };
    h.set_clothing_conditions(conditions);
    h.wet = precipitating(weather);
}

/// What follows the people's step `started` then (here, or on the sim thread with
/// `OMSI_SIM_THREAD`): the people who came and went drawn, the step closed, the validators'
/// sound in the buses, and what the people want of the traffic (stops, boarding, doors).
#[allow(clippy::too_many_arguments)]
pub(crate) fn humans_after_step(
    h: &mut humans::Humans,
    view: &mut PeopleView,
    dt: f32,
    world: &World,
    mut player: Option<&mut Player>,
    traffic: Option<&mut traffic::Traffic>,
    r: &Renderer,
    scene: &mut Scene,
    started: Instant,
) {
    // what the step did, drawn (people who came and went, coins on the desk)
    let mark = Instant::now();
    crate::view_sync::apply_people(h, view, world, r, scene);
    h.tick_done(dt, world, started, mark.elapsed().as_secs_f64() * 1000.0);
    if let Some(t) = traffic {
        h.ask_traffic(&mut t.sim);
    }
    // (what is left is the player's bus's)
    for (bus, stamper, ok) in h.take_stamped() {
        if let (None, Some(p)) = (bus, player.as_deref_mut()) {
            omsi_sim::people::report::fire_stamper(&mut p.vehicle, stamper, ok);
        }
    }
    for (bus, event) in h.take_sale_events() {
        if bus.is_some() {
            continue;
        }
        // The player's passenger has taken the ticket from the desk.
        if let SaleEvent::PassengerTookTicket(ticket_type) = event {
            if let Some(blocks) = view.ticket_blocks.as_mut() {
                if !blocks.take_ticket(ticket_type, r, scene) {
                    log::warn!(
                        "Passenger took ticket type {ticket_type}, \
                        but no matching ticket was found on the desk"
                    );
                }
            }
        }
        if let Some(p) = player.as_deref_mut() {
            let trigger = omsi_sim::people::report::sale_trigger(event);
            p.vehicle.host.fired_triggers.push(trigger.into());
        }
    }
}

/// The people's counts in the personnel file.
pub(crate) fn career_from_humans(career: &mut career::Career, h: &humans::Humans) {
    career.tickets = (h.tickets_sold as i32, h.ticket_cash as f64);
    career.boarded = h.boarded as i32;
    career.served = h.served as i32;
    career.stepped_in = h.stepped_in as i32;
    career.content = h.content as i32;
    career.ticket_requests = h.ticket_requests as i32;
    career.ticket_points = h.ticket_points as i32;
    career.set_upset(h.upset as i32);
}

/// The player's duty at `time`: a stop picked on the bus's HTML display, the stops served
/// (the personnel file, the journey's log), a change of trip typed into the IBIS, the
/// driver's timetable paper.
/// `game_clock`: the clock the journey's head line is written with (none: the bus's own).
/// `learn_loaded`: the stops of the tiles loaded are learnt first. `plugin_events`: where
/// skipped stops and the end of a trip are told to the plugins (none: a trip's end is
/// dropped, the skipped stops are kept).
#[allow(clippy::too_many_arguments)]
pub(crate) fn duty_step(
    d: &mut schedule::PlayerDuty,
    p: &mut Player,
    world: &World,
    career: &mut career::Career,
    journey: &mut Option<crate::journey::Journey>,
    root: &Path,
    time: f64,
    game_clock: Option<&omsi_sim::SimClock>,
    learn_loaded: bool,
    plugin_events: Option<&mut Vec<omsi_plugin::GameEvent>>,
    announce: omsi_sim::timetable_run::announce::Policy,
) -> Option<String> {
    if let Some(stop) = p.html_next_stop.take() {
        if d.skip_to(stop) {
            let (trip, k) = d.trip_for_ibis();
            p.ibis_to_stop(trip, k);
        }
    }
    if learn_loaded {
        d.learn_loaded(&world.data.peek().objects);
    }
    let due = (d.trip_index, d.next_stop);
    let served = d.update(&mut p.vehicle, time);
    // (the depot file's second recording of each stop, for the maps that keep two: a stock
    // IBIS steps on by itself only when a stop is left - see `auto_announce`; which of the
    // three a city announces is the options' (#4033))
    let mut note = None;
    if announce.any() {
        // (seconds of play, not the time of day: a night line runs past midnight, and a
        // clock that wraps would hold every press back until the same time the next day)
        let run = game_clock.unwrap_or(&p.vehicle.host.clock).run_time;
        p.announce.step(d, &mut p.vehicle, run, announce);
        // (#3281) where the game cannot announce, it says so once a trip rather than leaving the
        // player to guess
        if let Some(reason) = p.announce.take_note() {
            use omsi_sim::timetable_run::announce::QuietReason;
            let text = match reason {
                QuietReason::SingleRecordingHof => {
                    "Automatic announcements: this route's HOF keeps one recording per stop, so there is nothing to press for."
                }
                QuietReason::NoIbisKey => {
                    "Automatic announcements: this bus has no IBIS \"next stop\" key, so its announcements stay its own."
                }
                QuietReason::NoBusstopCounter => {
                    "Automatic announcements: this bus has no IBIS stop counter, so its announcements stay its own."
                }
                QuietReason::Off => "Automatic announcements are off.",
            };
            note = Some(omsi_ui::tr(text).into_owned());
        }
    }
    // (also one ended between frames: the last stop skipped from the menu; a trip reopened
    // by a page counts from its start again, and its next end is told too)
    if let Some(run) = d.take_reopened() {
        career.trip_reopened(run);
    }
    let ended = d.take_finished();
    if let Some((arrival, departure)) = served {
        // (what a breakdown cost is not the driver's lateness)
        let excused = |j: &crate::journey::Journey| j.own_lateness(due, arrival);
        career.stop_served(journey.as_ref().map_or(arrival, excused), departure);
    }
    {
        let clock = game_clock.unwrap_or(&p.vehicle.host.clock);
        let career = &*career;
        crate::journey::note(
            journey,
            d,
            due,
            served,
            p.vehicle.odometer_km(),
            root,
            || crate::journey::head(career, &world.global.name, &p.vehicle, clock),
        );
    }
    // the trip over, rated before the next one starts its ratings afresh (none for a
    // trip the bus was never driven on: a duty taken at its last stop)
    let rated = ended.as_ref().and_then(|f| career.trip_ended(f.run));
    // (the trip's summary, for the game to show)
    if let (Some(f), Some(j)) = (ended.as_ref(), journey.as_mut()) {
        let closed = |stop: usize| {
            d.trips
                .get(f.index)
                .and_then(|t| t.stops.get(stop))
                .is_some_and(|s| s.closed.is_some())
        };
        let done = j.trip_ended(f.index, career.trip_tally(f.run), closed, |km| {
            omsi_ui::units::Units::now().long_distance(km, 1)
        });
        if let Some(s) = done {
            career.log_trip(f.run, &d.line, &d.tour, &crate::game_lists::seat_key(p), s);
        }
    }
    if let Some(events) = plugin_events {
        use omsi_plugin::InfoValue::{Num, Text};
        if let Some((count, due_at, at)) = d.take_skipped() {
            crate::plugins::queue_event(
                events,
                "stops_skipped",
                vec![Num(count as f64), Num(due_at as f64), Num(at as f64)],
            );
        }
        if let (Some(f), Some([driving, comfort, tickets])) = (ended, rated) {
            crate::plugins::queue_event(
                events,
                "trip_done",
                vec![
                    Num(f.index as f64 + 1.0),
                    Text(f.how.as_str().into()),
                    Num(driving),
                    Num(comfort),
                    Num(tickets),
                ],
            );
        }
    }
    career.trip_driven(d.trip_run());
    p.update_duty_ibis(d);
    let mut fonts = world.fonts.lock();
    if let Err(e) = crate::schedule_paper::update_vehicle(&mut p.vehicle, d, &mut fonts) {
        log::warn!("driver timetable paper: {e:#}");
    }
    note
}

/// What a frame's spray pass has to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SprayJob {
    /// New dust may rise.
    pub(super) dust: bool,
    /// The road is dry: nothing but leaves, which need few of the lookups.
    pub(super) only_leaves: bool,
    /// No leaf comes up from under the snow.
    pub(super) snowy: bool,
}

impl SprayJob {
    /// `work`: whether water or dust is due, and may throw new dust (`spray_work`); `leaves`:
    /// some lie on the ground or fly.
    pub(crate) fn of(work: Option<bool>, leaves: bool, snowy: bool) -> Option<Self> {
        match work {
            Some(dust) => Some(SprayJob {
                dust,
                only_leaves: false,
                snowy,
            }),
            None => leaves.then_some(SprayJob {
                dust: false,
                only_leaves: true,
                snowy,
            }),
        }
    }
}

/// The tyres' spray (see `puddles`): what every vehicle's tyres throw up from the water on
/// the road, `wetness` as wet as the picture draws it, the air moving with `wind`. At a
/// lower `quality` (`rain::quality`) only the player's bus throws spray (1), or none (0):
/// what is in the air settles all the same. `tyre_dust` off (the setting, or snow on the
/// road) turns the optional dry-dirt dust off altogether, including under a roof and on the
/// frames after the rain.
#[allow(clippy::too_many_arguments)]
pub(crate) fn throw_spray(
    spray: &mut puddles::Spray,
    dt: f32,
    player: Option<&Player>,
    traffic: Option<&traffic::Traffic>,
    remotes: &lan::LanGame,
    eye: DVec3,
    wind: Vec3,
    world: &World,
    wetness: f32,
    quality: u8,
    SprayJob {
        dust: tyre_dust,
        only_leaves,
        snowy,
    }: SprayJob,
) {
    let mut vehicles: Vec<(u64, &omsi_sim::VehicleInstance)> = Vec::new();
    if let Some(p) = player.filter(|_| quality > 0) {
        vehicles.push((0, &p.vehicle));
    }
    if quality >= 2 {
        if let Some(t) = traffic {
            // (road vehicles only: an aircraft on its flight path - Bremen's gull, a plane
            // coming in to land - or a train threw spray from the wet road under it, where no
            // car was, #1330)
            vehicles.extend(
                t.cars
                    .iter()
                    .filter(|c| {
                        t.net
                            .lanes
                            .get(c.state.lane)
                            .is_some_and(|l| l.kind == omsi_sim::traffic::LaneKind::Street)
                    })
                    .map(|c| (c.id.wrapping_add(1), &c.vehicle)),
            );
        }
        vehicles.extend(
            remotes
                .remotes
                .iter()
                .map(|(id, r)| (puddles::REMOTE_KEY | *id as u64, r.vehicle())),
        );
    }
    if only_leaves {
        // (the player's bus stays: no leaf flies through its cab)
        vehicles.retain(|(key, v)| {
            *key == 0
                || v.physics.speed.abs() > 2.0
                    && v.position.distance(eye) < puddles::LEAF_RANGE + 20.0
        });
    }
    spray.frame(dt, &vehicles, eye, wind, &|x, y, z| {
        let leaves = !snowy && world.leaves_at(x, y);
        if only_leaves {
            return puddles::Water {
                leaves,
                ..Default::default()
            };
        }
        if world.roofed_at(x, y, z) {
            return puddles::Water {
                // (a roofed tyre can shed dust in the rain only when dust is enabled)
                dust: if tyre_dust {
                    puddles::dry_dust_of(world.surface_under(DVec3::new(x, y, z)), 0.0)
                } else {
                    0.0
                },
                leaves,
                ..Default::default()
            };
        }
        let mut w = puddles::water_at(x, y, world.wet_road_at(x, y, wetness));
        w.leaves = leaves;
        // (only a dry surface can throw dust, so a wet frame needs no lookup, and a
        // disabled setting leaves the water untouched even after the rain)
        if tyre_dust && wetness < 0.15 {
            w.dust = puddles::dry_dust_of(world.surface_under(DVec3::new(x, y, z)), wetness);
        }
        w
    });
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn traffic_dirt_step(
    wait: &mut f32,
    dt: f32,
    on: bool,
    world: Option<&World>,
    weather: Option<&omsi_content::weather::Weather>,
    wetness: f32,
    wind: Vec3,
    eye: DVec3,
    player: Option<&mut Player>,
    placed: &mut [Player],
    traffic: Option<&mut traffic::Traffic>,
    remotes: &lan::LanGame,
) {
    let (Some(world), Some(wt)) = (world.filter(|_| on && dt > 0.0), weather) else {
        // (once, `wait` stays below zero while it is off)
        if !on && *wait >= 0.0 {
            *wait = -1.0;
            for p in player.into_iter().chain(placed) {
                p.vehicle.traffic_front_dirt_rate = 0.0;
            }
            for c in traffic.into_iter().flat_map(|t| &mut t.sim.cars) {
                c.vehicle.traffic_front_dirt_rate = 0.0;
            }
        }
        return;
    };
    *wait = wait.max(0.0);
    let dt = omsi_scene::traffic_dirt::due(wait, dt);
    if dt <= 0.0 {
        return;
    }
    let anchor = player.as_ref().map(|p| p.vehicle.position);
    let max_r2 = omsi_scene::traffic_dirt::RANGE_SQ;
    let near = |pos: DVec3| {
        pos.distance_squared(eye) <= max_r2
            || anchor.is_some_and(|a| pos.distance_squared(a) <= max_r2)
    };
    let mut vehicles: Vec<(u64, bool, &mut omsi_sim::VehicleInstance)> = Vec::new();
    let mut extras: Vec<(u64, &omsi_sim::VehicleInstance)> = remotes
        .remotes
        .iter()
        .filter(|(_, r)| near(r.vehicle().position))
        .map(|(id, r)| (puddles::REMOTE_KEY | *id as u64, r.vehicle()))
        .collect();
    if let Some(p) = player {
        vehicles.push((0, false, &mut p.vehicle));
    }
    for (i, q) in placed.iter_mut().enumerate() {
        if near(q.vehicle.position) {
            vehicles.push((
                omsi_scene::traffic_dirt::PLACED_KEY | i as u64,
                false,
                &mut q.vehicle,
            ));
        } else {
            q.vehicle.traffic_front_dirt_rate = 0.0;
        }
    }
    if let Some(t) = traffic {
        let lanes = &t.sim.net.lanes;
        for c in &mut t.sim.cars {
            if lanes
                .get(c.state.lane)
                .is_some_and(|l| l.kind == omsi_sim::traffic::LaneKind::Street)
                && near(c.vehicle.position)
            {
                // (the buses alone gather it, as they do the snow: every dirty car near the
                // camera is drawn with the road dirt's shading)
                let key = c.id.wrapping_add(1);
                let file = c.vehicle.ty.def.path.extension();
                if file.is_some_and(|e| e.eq_ignore_ascii_case("bus")) {
                    vehicles.push((key, true, &mut c.vehicle));
                } else {
                    extras.push((key, &c.vehicle));
                }
            } else {
                c.vehicle.traffic_front_dirt_rate = 0.0;
            }
        }
    }
    let snow = wt.snow || wt.snow_on_road || precip_of(wt).0 == 2;
    omsi_scene::traffic_dirt::step(
        omsi_scene::traffic_dirt::TrafficEnv {
            world,
            wetness,
            snow,
            wind,
            dt,
            on,
        },
        &mut vehicles,
        &extras,
    );
}

/// The vehicles whose own lights shine (`lights::collect`): the player's, the AI's and the
/// other LAN players'.
pub(crate) fn light_vehicles<'a>(
    player: Option<&'a Player>,
    traffic: Option<&'a traffic::Traffic>,
    remotes: &'a lan::LanGame,
) -> Vec<&'a omsi_sim::VehicleInstance> {
    let mut vehicles: Vec<&omsi_sim::VehicleInstance> = Vec::new();
    if let Some(p) = player {
        vehicles.push(&p.vehicle);
    }
    if let Some(t) = traffic {
        vehicles.extend(t.cars.iter().map(|c| &c.vehicle));
    }
    vehicles.extend(remotes.remotes.values().map(|r| r.vehicle()));
    vehicles
}

/// The lighting a picture is drawn with: the weather's (`cloud_drift`, the roads' `wetness`;
/// `OMSI_WETNESS` in its place), dressed for the bus the camera may be in (`inside`) and the
/// player's (`driven`: the wind on its glass, `cabin_air`'s condensation and frost on it).
/// `animation_time` is the simulation's seconds the renderer animates the scene by (the rain
/// on the glass).
#[allow(clippy::too_many_arguments)]
pub(crate) fn picture_lighting(
    daylight: &omsi_sim::Daylight,
    weather: Option<&omsi_content::weather::Weather>,
    cloud_drift: [f64; 4],
    wetness: f32,
    snow_cover: f32,
    world: Option<&World>,
    inside: Option<&omsi_sim::VehicleInstance>,
    driven: Option<&omsi_sim::VehicleInstance>,
    cabin_air: &omsi_weather::condensation::CabinAir,
    settings: &crate::settings::Settings,
    animation_time: f32,
    sky: &crate::weather_setup::SkyState,
) -> omsi_render::Lighting {
    // the session's weather for Omsi.exe's daylight (the lamps, `Envir_Brightness`)
    let sky_weather = weather.map(omsi_weather::conditions::daylight_weather);
    omsi_sim::daylight::set_sky_weather(sky_weather.unwrap_or_default());
    let mut lighting = match weather {
        Some(w) => weather_lighting(
            daylight,
            w,
            cloud_drift,
            wetness,
            snow_cover,
            settings.shadows && !settings.light(),
            settings.brightness,
            sky,
        ),
        None => lights::lighting_from(daylight, 50000.0),
    };
    lighting.lamp_shadows &= settings.lamp_shadows;
    // Cloud rendering follows the live menu option; the weather/precipitation remains.
    if !settings.clouds {
        lighting.cloud_density = 0.0;
        lighting.cloud_layer = None;
    }
    (lighting.snow, lighting.wetness) = omsi_weather::conditions::snow_or_water(
        lighting.snow,
        omsi_weather::conditions::drawn_wetness(
            omsi_cfg::flags::OMSI_WETNESS.parse().unwrap_or(wetness),
        ),
    );
    dress_lighting(&mut lighting, world, inside, settings);
    // (the air the glass meets: the bus's own speed against the weather's wind)
    lighting.glass_wind = driven
        .map(crate::lights::vehicle_velocity)
        .unwrap_or_default()
        - weather.map(crate::rain::weather_wind).unwrap_or_default();
    lighting.animation_time = Some(animation_time);
    lighting.condensation = cabin_air.appearance_with(settings.window_mist);
    // (the cabin's air against the street's cold decides how much ice grows on the panes;
    // the defroster's reach is how far up the windscreen it has cleared)
    let outside = weather.map_or(cabin_air.temp, |w| w.temp.0);
    lighting.glass_frost = if settings.window_frost {
        omsi_weather::condensation::frost(cabin_air, outside)
    } else {
        0.0
    };
    // (another bus the camera rides in keeps its own glass)
    if settings.windshield_imperfections
        && let (Some(seen), Some(own)) = (inside, driven)
        && std::ptr::eq(seen, own)
    {
        lighting.windshield_imperfections = 1.0;
        lighting.windshield_imperfections_seed = own.windshield_seed();
    }
    lighting.glass_defrost = omsi_weather::condensation::defrost(cabin_air);
    lighting.glass_snow = driven.is_some_and(|v| v.glass_holds_snow());
    lighting.cabin_light = inside.map(|v| v.interior_light()).unwrap_or(0.0);
    // an LED panel's dots burn this much above their own colour (16 levels,
    // see `Settings::led_glow`); the panel's picture and its mask are held at
    // this mip level at most (`Settings::led_mips`)
    lighting.led_glow = settings.led_glow as f32 * 0.25;
    lighting.led_mips = settings.led_mips;
    // the enhanced clouds marched in fewer steps (`Settings::cloud_quality`)
    lighting.low_clouds = settings.cloud_quality == "low";
    omsi_scene::road_snow::light(&mut lighting, settings.road_snow);
    lighting
}

/// The pitch and roll `body_rotation` turns the body by, as sin, cos, sin, cos: a body
/// turned round by a negative `[boogies]` leans the other way in its own frame.
fn pane_tilt(v: &omsi_sim::VehicleInstance) -> [f32; 4] {
    let turn = if omsi_sim::vehicle::body_reversed(&v.ty.def, false) {
        -1.0
    } else {
        1.0
    };
    let (p, b) = ((turn * v.pitch).to_radians(), (turn * v.bank).to_radians());
    [p.sin(), p.cos(), b.sin(), b.cos()]
}

/// What the lighting needs of the bus the camera may be in (`inside`: its box keeps the
/// weather out, its floor and its rear sections' hold no puddles) and of the settings.
pub(crate) fn dress_lighting(
    lighting: &mut omsi_render::Lighting,
    world: Option<&World>,
    inside: Option<&omsi_sim::VehicleInstance>,
    settings: &crate::settings::Settings,
) {
    // (the box is in the model frame: a body a negative [boogies] turns round has it the
    // other way round on its path. Without a `[boundingbox]`, the model's box: the 71-623
    // tram declares none, and with no box at all its classic headlight lit its own front, #4559)
    // (taken once: without a `[boundingbox]` it is folded from every mesh's box)
    let boxed = inside.and_then(|v| v.ty.body_box().map(|bb| (v, bb)));
    lighting.inside_glass = inside.and_then(|v| v.glazed_box());
    lighting.inside_bonnet = inside.and_then(|v| v.bonnet());
    lighting.inside = boxed.map(|(v, bb)| (v.position, v.body_heading(), bb));
    lighting.inside_rotation = boxed.map(|(v, _)| v.body_rotation());
    lighting.pane_tilt = boxed.map_or([0.0, 1.0, 0.0, 1.0], |(v, _)| pane_tilt(v));
    let puddle_surface = lighting
        .inside
        .and_then(|(o, _, _)| world.and_then(|w| w.puddle_surface(o)));
    lighting.puddle_ground = puddle_surface.map(|(h, _)| h);
    lighting.puddle_normal = puddle_surface.map_or(glam::Vec3::Z, |(_, n)| n);
    lighting.puddle_parts = inside
        .into_iter()
        .flat_map(|v| &v.trailers)
        .filter_map(|t| {
            // (a part coupled the other way round stands turned about its own origin, as in
            // `omsi_scene::rain::vehicle_boxes`: the model's box is off its middle)
            let heading = if t.reversed {
                t.heading + 180.0
            } else {
                t.heading
            };
            t.ty.body_box().map(|bb| (t.position, heading, bb))
        })
        .take(3)
        .collect();
    lighting.detail = settings.detail_textures;
    lighting.ground_bump = settings.ground_bump;
    lighting.windy_trees = settings.windy_trees();
    lighting.moving_tree_shadows = settings.moving_tree_shadows;
    lighting.stars_twinkle = settings.stars_twinkle;
    if !settings.rain_lights {
        lighting.rain_lights = 0.0;
    }
    lighting.night_brightness = settings.night_brightness;
    lighting.brightness = settings.brightness;
    lighting.colour_grade = settings.colour_grade;
    lighting.colour_saturation = settings.colour_saturation;
    lighting.colour_contrast = settings.colour_contrast;
    lighting.tone_mapping = settings.tone_mapping;
    lighting.reflection_strength = settings.reflections;
    lighting.road_glare = settings.road_glare;
    lighting.puddles = match settings.puddles.as_str() {
        "off" => 0,
        "low" => 1,
        _ => 2,
    };
}

/// The time of day and the departure displays' boards (without a timetable only the clock).
pub(crate) fn departure_boards(
    schedule: Option<&mut schedule::Schedule>,
    world: &World,
    traffic: Option<&traffic::Traffic>,
    duty: Option<&schedule::PlayerDuty>,
    clock: &omsi_sim::SimClock,
) {
    match schedule {
        Some(s) => s.update_boards(world, traffic, duty, clock),
        None => world.timetable_boards.lock().clock = Some(clock.clone()),
    }
}

/// The mirror panels follow the bus's mirrors (their aspects and glass from the world).
pub(crate) fn mirror_hud_sync(
    hud: &mut crate::mirror_hud::MirrorHud,
    world: &World,
    p: &Player,
    mode: u8,
    blinkers: bool,
) {
    hud.set_aspects(&world.mirror_aspect.lock());
    hud.set_glass(&world.mirror_glass.lock());
    hud.sync(p, mode);
    // (with `mirror_hud_blinkers` only the panels of the side flashing, #3292)
    hud.follow_blinkers(blinkers.then(|| omsi_lan::game::indicator(&p.vehicle)));
}

/// The mirror panels over the picture, in the interface's `viewport` (see
/// `Settings::hud_viewport`); `cursor` in the viewport's pixels.
pub(crate) fn push_mirror_hud(
    hud: &crate::mirror_hud::MirrorHud,
    scene: &mut Scene,
    world: &World,
    viewport: [f32; 4],
    cursor: (f32, f32),
) {
    let start = scene.overlays.len();
    hud.push(scene, world, viewport[2], viewport[3], cursor);
    scene.shift_overlays(start, viewport[0]);
}

/// The switches `switches.cfg` configures, as the traffic's board has them: their rest position,
/// how they are operated and the signal object that locks them.
fn switch_rules(
    transit: &omsi_transit::TransitData,
) -> Vec<omsi_sim::ai_traffic::blocks::SwitchRule> {
    use omsi_sim::ai_traffic::blocks::{SwitchDrive, SwitchRule};
    transit
        .switches
        .list
        .iter()
        .filter_map(|w| {
            let object = w.object?;
            Some(SwitchRule {
                object,
                default_path: w.default_path(),
                drive: match w.drive {
                    omsi_transit::infra::Drive::Auto => SwitchDrive::Auto,
                    omsi_transit::infra::Drive::Manual => SwitchDrive::Manual,
                    omsi_transit::infra::Drive::Interlocked => SwitchDrive::Interlocked,
                },
                locked_by: w
                    .locked_by
                    .as_deref()
                    .and_then(|s| {
                        transit
                            .signals
                            .signals
                            .iter()
                            .find(|x| x.id.eq_ignore_ascii_case(s))
                    })
                    .and_then(|s| s.object),
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "steps_tests.rs"]
mod tests;

/// The horns of the player's bus and of the LAN players' buses into the one stream the
/// waiting people and the double-parked cars answer (`HornEvents`).
fn note_horns(
    h: &mut omsi_sim::horn_events::HornEvents,
    player: Option<&Player>,
    remotes: &lan::LanGame,
) {
    use omsi_sim::horn_events::{HornEvents, HornPress};
    let press = |key, v: &omsi_sim::VehicleInstance| HornPress {
        key,
        position: v.position,
        heading: v.heading,
        bounding_box: HornPress::outline(v.ty.def.bounding_box),
    };
    if let Some(p) = player {
        h.note_count(p.vehicle.host.honks, press(p.uid, &p.vehicle));
    }
    for (id, r) in &remotes.remotes {
        h.note_sounding(r.horn_on(), press(HornEvents::remote_key(*id), r.vehicle()));
    }
}
