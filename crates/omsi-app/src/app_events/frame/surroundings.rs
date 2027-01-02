//! The clock, the weather, the lights, the rain and the scenery's scripts in the window's
//! frame.

use super::*;

impl App {
    /// The METAR sync, the clock and the weather; the street lamps and the lit windows by the
    /// daylight, which the bus's scripts are told. The frame's daylight.
    pub(super) fn frame_weather(&mut self, dt: f32) -> omsi_sim::Daylight {
        // (the METAR sync: the report's weather, in real time)
        self.tick_metar(dt);
        self.tick_tomorrow();
        if !self.paused {
            // (the time speed: the settings', or the session's in LAN play)
            let speed = self.time_speed();
            self.clock.advance(dt * speed as f32);
            // (the real-time sync: the device's date and time, whatever the speed was)
            self.sync_real_time();
            if let Some(t) = self.session.traffic.as_mut() {
                t.time_scale = speed;
            }
            self.tick_weather(dt * speed as f32, dt);
        } else if self.session.weather_blend.is_some() {
            // (a preset picked in the paused menu: the change goes over in real time)
            self.tick_weather(dt, dt);
        }
        let daylight = omsi_sim::Daylight::compute_with_location(
            &self.clock,
            self.session.envir.as_ref(),
            self.session.sky.metar_sun.coordinates(),
        );
        // (the avatars' faces yawn late in the evening)
        crate::view_sync::people::set_hour((self.clock.time / 3600.0).rem_euclid(24.0) as f32);
        let lamps = self.session.lamps_on != Some(daylight.lamps_on);
        self.session.lamps_on = Some(daylight.lamps_on);
        // the lit windows of the houses by their [NightMapMode] timetable (once a
        // second: tiles come and go, and the hours pass)
        let night_modes = self.perf.total_frames % 60 == 0;
        if let (Some(w), Some(r), Some(scene)) = (
            self.world.as_ref(),
            self.renderer.as_ref(),
            self.scene.as_mut(),
        ) {
            steps::world_lamps(w, r, scene, &self.clock, &daylight, lamps, night_modes);
        }
        if night_modes {
            self.follow_date();
        }
        if let Some(p) = self.player.as_mut() {
            steps::tell_surroundings(
                p,
                self.world.as_deref(),
                &daylight,
                self.session.weather.as_ref(),
                self.session.wetness,
            );
        }
        crate::weather_setup::tell_sounds_of_snow(self.session.weather.as_ref());
        daylight
    }
}

fn dusty_surface(surface: u8) -> bool {
    matches!(surface, 3 | 4 | 5)
}

/// The player's wheel surfaces come from its scripts (`Axle_SurfaceID_`).
fn has_dusty_tyre(v: &omsi_sim::VehicleInstance) -> bool {
    v.rigid
        .as_ref()
        .is_some_and(|r| r.wheels.iter().any(|w| dusty_surface(w.surface)))
}

/// Other vehicles' surfaces are read from the world under their wheels: only the
/// player's bus is told its `Axle_SurfaceID_` variables.
fn has_dusty_tyre_under(world: &omsi_scene::World, v: &omsi_sim::VehicleInstance) -> bool {
    has_dusty_tyre_at(v, |at| world.surface_under(at))
}

/// Whether a tyre of `v` stands on a dusty surface (`surface_at` a contact point): the same
/// contacts the spray is thrown from (`puddles::vehicle_tyres`), so a traffic car or a LAN
/// copy without a rigid body is looked under at its axles, and trailers are too.
fn has_dusty_tyre_at(
    v: &omsi_sim::VehicleInstance,
    surface_at: impl Fn(DVec3) -> Option<u8>,
) -> bool {
    let mut tyres = Vec::new();
    puddles::vehicle_tyres(v, 0, &mut tyres);
    tyres
        .iter()
        .any(|t| surface_at(t.contact).is_some_and(dusty_surface))
}

/// The gate over vehicles already gathered: the player's bus needs some spray quality, the
/// AI cars and other players' buses need the full one. Kept apart from the frame's types so
/// the surface sources and both thresholds can be tested directly.
fn any_dusty_tyre_in<'a>(
    player: Option<&'a omsi_sim::VehicleInstance>,
    traffic: impl IntoIterator<Item = &'a omsi_sim::VehicleInstance>,
    remotes: impl IntoIterator<Item = &'a omsi_sim::VehicleInstance>,
    rain_quality: u8,
    under: impl Fn(&omsi_sim::VehicleInstance) -> bool,
) -> bool {
    player
        .filter(|_| rain_quality > 0)
        .is_some_and(has_dusty_tyre)
        || (rain_quality >= 2
            && (traffic.into_iter().any(|v| under(v)) || remotes.into_iter().any(|v| under(v))))
}

pub(crate) fn any_dusty_tyre(
    world: &omsi_scene::World,
    player: Option<&Player>,
    traffic: Option<&traffic::Traffic>,
    remotes: &lan::LanGame,
    rain_quality: u8,
) -> bool {
    any_dusty_tyre_in(
        player.map(|p| &p.vehicle),
        traffic
            .into_iter()
            .flat_map(|t| t.cars.iter().map(|c| &c.vehicle)),
        remotes.remotes.values().map(|r| r.vehicle()),
        rain_quality,
        |v| has_dusty_tyre_under(world, v),
    )
}

/// Whether the spray pass has work: rain water, dry dust off a dusty tyre, or sprites left
/// over from the last frame that still have to fade out.
fn spray_due(wetness: f32, dry_dirt: bool, active: bool) -> bool {
    wetness > 0.0 || dry_dirt || active
}

/// The spray pass of a frame: None when it has no work (`spray_due`), else whether it may
/// throw new dust. Snow on the road stops the dust itself, not only the dry-dirt reason to
/// run the pass: a pass kept alive by wet roads or fading sprites in a snow transition must
/// not shed new dust either (roofed wheels look at no wetness). `dusty`: whether a tyre is on
/// a dusty surface, asked only when it matters.
fn spray_work(
    tyre_dust: bool,
    snowy: bool,
    wetness: f32,
    active: bool,
    dusty: impl FnOnce() -> bool,
) -> Option<bool> {
    let dust = tyre_dust && !snowy;
    let dry_dirt = dust && wetness < 0.15 && dusty();
    spray_due(wetness, dry_dirt, active).then_some(dust)
}

/// `spray_work` for the offscreen run's spray pass, with the window's dry-dirt and snow policy:
/// a dry dirt road starts dust there too, snow stops new dust.
pub(crate) fn offscreen_spray_work(
    tyre_dust: bool,
    snowy: bool,
    wetness: f32,
    active: bool,
    dusty: impl FnOnce() -> bool,
) -> Option<bool> {
    spray_work(tyre_dust, snowy, wetness, active, dusty)
}

/// The tyres' spray, and with `tyre_dust` on their dust off a dry dirt road (#1620), into
/// the frame's smoke: the pass runs while there is water on the road, a dusty tyre on a dry
/// frame, or sprites still fading out. `vehicles`: the player's bus, the traffic and the
/// other players' buses; the last tuple is (wetness, snow on the road, rain quality, dt).
#[allow(clippy::too_many_arguments)]
fn tyre_spray(
    spray: &mut puddles::Spray,
    smoke: &mut Vec<omsi_render::SmokeParticle>,
    profile: &mut crate::profile_keys::ProfileTimes,
    vehicles: (Option<&Player>, Option<&traffic::Traffic>, &lan::LanGame),
    w: &omsi_scene::World,
    settings: &crate::settings::Settings,
    (eye, wind): (DVec3, Vec3),
    (wetness, snowy, rain_quality, dt): (f32, bool, u8, f32),
) {
    let (player, traffic, remotes) = vehicles;
    let work = spray_work(
        settings.tyre_dust,
        snowy,
        wetness,
        spray.has_spray(),
        || any_dusty_tyre(w, player, traffic, remotes, rain_quality),
    );
    let job = steps::SprayJob::of(work, !spray.is_empty() || (!snowy && w.has_leaves()), snowy);
    let Some(job) = job.filter(|_| !omsi_cfg::flags::OMSI_NO_SPRAY.is_set()) else {
        return;
    };
    let started = Instant::now();
    steps::throw_spray(
        spray,
        dt,
        player,
        traffic,
        remotes,
        eye,
        wind,
        w,
        wetness,
        rain_quality,
        job,
    );
    spray.sprites(eye, smoke);
    profile.add(
        crate::profile_keys::ProfKey::LightsSpray,
        started.elapsed().as_secs_f64(),
    );
}

fn people_breath(
    people: &mut view_sync::PeopleView,
    scene: &mut omsi_render::Scene,
    on: bool,
    dt: f32,
    weather: &omsi_content::weather::Weather,
    eye: DVec3,
    vehicles: &[&omsi_sim::VehicleInstance],
) {
    people.breathe(on, dt, weather.temp.0, steps::spray_wind(weather), eye);
    let from = scene.smoke.len();
    people.breath.sprites(eye, &mut scene.smoke);
    puddles::keep_out_of_cab(vehicles, eye, &mut scene.smoke, from);
}

crate::app::stage_ctx!(
    /// The lights' stage's part of the game: the lamps, the rain and the spray, the sounds of the world around.
    LightsCx {
        reads: [clock, world, net, view, menus, integrations],
        writes: [perf, sound, weather, people, gfx, traffic, player]
    }
);

/// The lights (the lamps' cones, the light maps, every light that shines), the rain and
/// the snow, the cabin air, the tyres' spray and the sounds of the street.
pub(super) fn lights(mut cx: LightsCx, dt: f32, daylight: omsi_sim::Daylight, behind: f32) {
    // the lamps' cones in fog and falling rain or snow, and new light pictures
    let enhanced = cx
        .gfx
        .renderer
        .as_ref()
        .is_some_and(|r| !r.options.no_enhanced && !r.options.enhanced_sky);
    let cone = lights::ConeWeather {
        enhanced,
        ..cx.weather
            .weather
            .as_ref()
            .map(|wt| lights::ConeWeather::of(wt, daylight.night))
            .unwrap_or_default()
    };
    update_light_textures_snow_and_scrape(&mut cx, dt);
    if let (Some(w), Some(scene), Some(cam)) = (
        cx.world.world.as_ref(),
        cx.gfx.scene.as_mut(),
        cx.view.camera.as_ref(),
    ) {
        // (the cars' lamps where their meshes are drawn: between the traffic's last two
        // steps, as the view sync puts them - at the step's own pose a car's glow ran up to a
        // step ahead of its body, in and out of it at speed, and the lamps seemed to flicker)
        if let Some(t) = cx.traffic.traffic.as_mut() {
            t.sim.show_between_at(behind);
        }
        let vehicles = steps::light_vehicles(
            cx.player.player.as_ref(),
            cx.traffic.traffic.as_ref(),
            &cx.net.remotes,
        );
        let __tc = Instant::now();
        lights::collect(
            w,
            scene,
            &daylight,
            cam.position,
            &vehicles,
            cone,
            lights::VehicleSmoke::from_setting(&cx.common.settings.vehicle_smoke),
            cx.player.player.is_some(),
            cx.common.settings.traffic_headlights,
        );
        if let Some(wt) = &cx.weather.weather {
            people_breath(
                &mut cx.gfx.gfx.sim_view.people,
                scene,
                cx.common.settings.cold_breath,
                if *cx.clock.paused { 0.0 } else { dt },
                wt,
                cam.position,
                &vehicles,
            );
            view_sync::animals::step(
                &mut cx.gfx.gfx.sim_view.animals,
                if *cx.clock.paused { 0.0 } else { dt },
                cx.common.settings,
                &view_sync::animals::Street {
                    world: w,
                    net: cx.traffic.traffic.as_ref().map(|t| &t.sim.net),
                    people: cx.people.humans.as_ref(),
                    weather: wt,
                    sun_and_day: (daylight.altitude_deg, cx.clock.clock.day_of_year),
                    eye: cam.position,
                    on_foot: cx.view.view == "foot",
                },
                &vehicles,
                cx.gfx.renderer.as_ref(),
                scene,
            );
        }
        drop(vehicles);
        traffic::signals::blue_lights(cx.traffic.traffic.as_mut(), scene, cam);
        if cx.view.cam.flashlight {
            match cx.view.cam.flashlight_aim {
                Some(d) => lights::flashlight_toward(scene, cam, d),
                None => lights::flashlight_ahead(scene, cam),
            }
        }
        if let Some(p) = cx.player.player.as_ref() {
            if let Some(tv) = p.trolley_view.as_ref() {
                tv.push_effects(scene, &p.vehicle);
            }
            p.panto_fx.push_effects(scene);
        }
        if let Some(hub) = cx.integrations.plugins.as_ref().map(|p| p.hub.clone()) {
            let bus = cx.player.player.as_ref().map(|p| &p.vehicle);
            plugin_lights(scene, &hub, bus);
        }
        if let Some(t) = cx.traffic.traffic.as_ref() {
            camera_flashes(scene, &t.sim.speed_cameras.flashes);
        }
        cx.perf.profile.add(
            crate::profile_keys::ProfKey::LightsCollect,
            __tc.elapsed().as_secs_f64(),
        );
        // the object editor's pick: a magenta glow over it
        if let Some(id) = cx.menus.menus.editor.as_ref().and_then(|e| e.selected) {
            let at = w.edit_objects.lock().get(&id).map(|o| o.pos);
            let moved = w
                .object_edits
                .lock()
                .get(&id)
                .map(|e| e.moved)
                .unwrap_or_default();
            if let Some(p) = at {
                scene.coronas.push(omsi_render::Corona {
                    position: p + moved + glam::DVec3::Z * 3.0,
                    size: 0.6,
                    color: [1.0, 0.1, 0.9],
                    brightness: 2.0,
                    ..Default::default()
                });
            }
        }
        // (set below while there is weather; none without)
        omsi_sim::particles::set_road_water(None);
        if let Some(wt) = &cx.weather.weather {
            let (kind, rate) = precip_of(wt);
            let rain_quality = crate::rain::quality_of(&cx.common.settings.rain_quality);
            w.settings.set_rain_quality(rain_quality);
            cx.weather.rain.set(kind, rate, rain_quality);
            cx.weather.rain.set_temperature(wt.temp.0);
            // [wind] direction (deg) speed (m/s)
            let wind = crate::rain::weather_wind(wt);
            let spray_wind = steps::spray_wind(wt);
            let __tr = Instant::now();
            // (the bus the camera rides with: in it or following it, not a free camera)
            let riding = matches!(cx.view.view.as_str(), "driver" | "pax" | "outside");
            let carried = cx
                .player
                .player
                .as_ref()
                .filter(|_| riding)
                .map(|p| crate::lights::vehicle_velocity(&p.vehicle))
                .unwrap_or_default();
            cx.weather.rain.tick(
                if *cx.clock.paused { 0.0 } else { dt },
                carried,
                wind,
                scene,
            );
            // the player's bus's cabin air and the condensation on its glass
            if let Some(p) = cx.player.player.as_ref() {
                steps::cabin_air_step(
                    &mut cx.weather.cabin_air,
                    if *cx.clock.paused { 0.0 } else { dt },
                    p,
                    wt,
                    cx.people.humans.as_ref(),
                );
            }
            cx.perf.profile.add(
                crate::profile_keys::ProfKey::LightsRain,
                __tr.elapsed().as_secs_f64(),
            );
            // what every vehicle's tyres throw up from the water on the road: the
            // puddles and the wet asphalt the renderer draws (the same wetness:
            // none under snow, OMSI_WETNESS as the picture takes it)
            let wetness = puddles::road_wetness(*cx.weather.wetness, wt.snow);
            // (the vehicles' own wheel spray goes with the same water: only through puddles -
            // in snow it keeps the scripts' own slush)
            let snowy = wt.snow || wt.snow_on_road || kind == 2;
            if !snowy {
                omsi_sim::particles::set_road_water(Some(puddles::road_water_hook(w, wetness)));
            }
            tyre_spray(
                &mut cx.weather.spray,
                &mut scene.smoke,
                &mut cx.perf.profile,
                (
                    cx.player.player.as_ref(),
                    cx.traffic.traffic.as_ref(),
                    &cx.net.remotes,
                ),
                w,
                cx.common.settings,
                (cam.position, spray_wind),
                (
                    wetness,
                    snowy,
                    rain_quality,
                    if *cx.clock.paused { 0.0 } else { dt },
                ),
            );
            // the rain heard in the street and the footsteps on the pavement
            if let (Some(amb), Some(a)) = (cx.sound.ambience.as_mut(), cx.sound.audio.as_ref()) {
                let steps = cx
                    .people
                    .humans
                    .as_mut()
                    .map(|h| h.take_footfalls())
                    .unwrap_or_default();
                let vol = cx.common.settings.vol_passengers;
                let waiting = &mut cx.sound.voices_waiting;
                play_voices(
                    cx.people.humans.as_mut(),
                    a,
                    waiting,
                    vol,
                    cx.view.cam.in_cab,
                );
                play_knocks(cx.people.humans.as_mut(), a, vol);
                if let Some(h) = cx.people.humans.as_mut() {
                    play_cries(h, a, &mut cx.sound.cries, vol, cx.view.cam.in_cab);
                }
                let inside = cx.view.cam.heard_inside;
                let __tm = Instant::now();
                // openOMSI's ambience; with its recordings the street's rain is its own
                let ours = if let Some(s) = cx.sound.soundscape.as_mut() {
                    s.enabled = cx.common.settings.ambient;
                    s.volume = cx.common.settings.vol_ambient;
                    let people = cx
                        .people
                        .humans
                        .as_ref()
                        .map(|h| {
                            h.people
                                .iter()
                                .filter(|p| (p.position - cam.position).length() < 40.0)
                                .count() as u32
                        })
                        .unwrap_or(0);
                    let open = cx
                        .player
                        .player
                        .as_ref()
                        .filter(|_| cx.view.cam.in_cab)
                        .and_then(|p| p.vehicle.var("Snd_OutsideVol"))
                        .unwrap_or(0.0);
                    // the flashes the picture showed: their thunder comes at the speed of sound
                    if let Some(r) = cx.gfx.renderer.as_mut() {
                        for (delay, distance, dir) in r.take_strikes() {
                            s.thunder(delay, distance, dir, cam.position);
                        }
                    }
                    s.update(
                        a,
                        crate::soundscape::Moment {
                            world: cx.world.world.as_deref(),
                            weather: Some(wt),
                            clock: &*cx.clock.clock,
                            sun: daylight.altitude_deg,
                            wetness,
                            ear: cam.position,
                            inside,
                            open,
                            people,
                            paused: *cx.clock.paused,
                            dt,
                            acoustics: cx.common.settings.audio_acoustics,
                        },
                    );
                    s.active()
                } else {
                    false
                };
                cx.perf.profile.add(
                    crate::profile_keys::ProfKey::LightsSoundscape,
                    __tm.elapsed().as_secs_f64(),
                );
                amb.update(
                    a,
                    dt,
                    if ours { (0, 0.0) } else { (kind, rate) },
                    inside,
                    street_condition(wt, *cx.weather.wetness),
                    cam.position,
                    &steps,
                );
                cx.perf.profile.add(
                    crate::profile_keys::ProfKey::LightsAmbience,
                    __tm.elapsed().as_secs_f64(),
                );
                if let Some(every) = debug_sound_every() {
                    static LAST: std::sync::atomic::AtomicU32 =
                        std::sync::atomic::AtomicU32::new(u32::MAX);
                    let bucket = (cx.clock.clock.time / every as f64) as u32;
                    if LAST.swap(bucket, std::sync::atomic::Ordering::Relaxed) != bucket {
                        log::info!(
                            "sound: environment - {} (precip {kind} {rate:.2}, StreetCond {:.2}, {} voices)",
                            amb.last,
                            street_condition(wt, *cx.weather.wetness),
                            a.voice_count()
                        );
                        if let Some(sc) = cx.sound.soundscape.as_mut() {
                            let heard = sc.take_heard();
                            log::info!("sound: ambience - {}; heard {heard}", sc.last);
                        }
                    }
                }
            }
        }
        if let Some(t) = cx.traffic.traffic.as_mut() {
            t.sim.show_actual();
        }
    }
}

/// What the passengers say, where they stand. A clip heard for the first time is read in the
/// background and the line spoken as soon as it is there (read here, in the frame, it stalled
/// the picture); one still not read after two seconds is let go.
fn play_voices(
    humans: Option<&mut crate::humans::Humans>,
    a: &omsi_audio::AudioEngine,
    waiting: &mut Vec<(omsi_sim::people::VoiceLine, Instant)>,
    gain: f32,
    in_cab: bool,
) {
    let said = humans.map(|h| h.take_voice_lines()).unwrap_or_default();
    waiting.extend(said.into_iter().map(|line| (line, Instant::now())));
    waiting.retain(|(line, since)| {
        if !a.clips_ready(std::slice::from_ref(&line.path)) {
            return since.elapsed() < std::time::Duration::from_secs(2);
        }
        if let Some(clip) = a.load_clip(&line.path) {
            // (an avatar's lips move with it)
            crate::view_sync::people::speak(line.speaker, &clip);
            a.play(
                clip,
                omsi_audio::mixer::VoiceParams {
                    gain,
                    position: Some(omsi_audio::place::near(line.position)),
                    range: 3.0,
                    ..Default::default()
                }
                .in_the_cab(line.own_bus && in_cab),
            );
        }
        false
    });
}

fn update_light_textures_snow_and_scrape(cx: &mut LightsCx, dt: f32) {
    play_scrape(cx);
    play_glass(cx);
    if let Some(r) = cx.gfx.renderer.as_mut() {
        lights::upload_corona_textures_when_read(r);
    }
    // the tile light maps around the camera, for the roads' night light
    let __ta = Instant::now();
    if let (Some(w), Some(r), Some(cam)) = (
        cx.world.world.as_ref(),
        cx.gfx.renderer.as_ref(),
        cx.view.camera.as_ref(),
    ) {
        w.update_light_map_atlas(r, cam.position);
    }
    cx.perf.profile.add(
        crate::profile_keys::ProfKey::LightsAtlas,
        __ta.elapsed().as_secs_f64(),
    );
    // the roads' and roofs' built-up snow, its ruts and tracks (omsi_scene::road_snow)
    let __ts = Instant::now();
    if let (Some(r), Some(cam), Some(scene)) = (
        cx.gfx.renderer.as_ref(),
        cx.view.camera.as_ref(),
        cx.gfx.scene.as_mut(),
    ) {
        let sim_dt = if *cx.clock.paused {
            0.0
        } else {
            dt * crate::app_impl::time_speed(cx.common.settings, cx.net) as f32
        };
        let dirt_wind = cx
            .weather
            .weather
            .as_ref()
            .map_or(Vec3::ZERO, steps::spray_wind);
        steps::traffic_dirt_step(
            &mut cx.gfx.gfx.sim_view.dirt_wait,
            if *cx.clock.paused { 0.0 } else { dt },
            cx.common.settings.procedural_dirt,
            cx.world.world.as_deref(),
            cx.weather.weather.as_ref(),
            *cx.weather.wetness,
            dirt_wind,
            cam.position,
            cx.player.player.as_mut(),
            &mut cx.player.placed,
            cx.traffic.traffic.as_mut(),
            &cx.net.remotes,
        );
        let (v, p, view) = (
            omsi_scene::road_snow::vehicles(
                cx.player.player.as_ref().map(|p| &p.vehicle),
                cx.traffic.traffic.as_deref(),
            ),
            cx.player.player.as_ref(),
            &cx.gfx.gfx.sim_view.traffic,
        );
        omsi_scene::road_snow::frame(
            r,
            sim_dt,
            cx.weather.weather.as_ref(),
            cam.position,
            cx.traffic.traffic.as_ref().map(|t| &t.net),
            &v,
        );
        // the road dirt on the vehicles near the camera (omsi_scene::road_dirt)
        // (the vehicles the player placed and left keep theirs: with their own dirt
        // overlays hidden and no road dirt they stood there washed clean)
        let mut dirty = v.clone();
        dirty.extend(cx.player.placed.iter().map(|q| (0, &q.vehicle)));
        omsi_scene::road_dirt::frame(r, cx.common.settings.procedural_dirt, cam.position, &dirty);
        omsi_scene::road_snow::show_roofs(r, scene, v.iter().map(|x| x.0), |k| {
            if k == 0 {
                p.map(|p| (&p.render, &p.trailer_renders[..]))
            } else {
                view.car(k - 1).map(|c| (&c.body, &c.trailers[..]))
            }
        });
    }
    cx.perf.profile.add(
        crate::profile_keys::ProfKey::LightsSnow,
        __ts.elapsed().as_secs_f64(),
    );
}

crate::app::stage_ctx!(
    /// The scripted stage's part of the game: the boards, the route arrows, the scenery's scripts.
    ScriptedCx {
        reads: [clock, duty, view, sound],
        writes: [world, traffic, player, gfx, perf]
    }
);

/// The departure boards, the map's route arrows and the scenery's scripts.
pub(super) fn scripted(cx: ScriptedCx, dt: f32, daylight: omsi_sim::Daylight) {
    let dt = if *cx.clock.paused { 0.0 } else { dt };
    if let (Some(w), Some(r), Some(scene), Some(cam)) = (
        cx.world.world.as_ref(),
        cx.gfx.renderer.as_ref(),
        cx.gfx.scene.as_mut(),
        cx.view.camera.as_ref(),
    ) {
        let traffic = cx.traffic.traffic.as_ref();
        let phase = |c: usize, li: usize| {
            traffic
                .map(|t| t.light_vars(c, li))
                .unwrap_or((omsi_sim::traffic::UNLINKED_PHASE as f32, 0.0))
        };
        let __tb = Instant::now();
        if let Some(p) = cx.player.player.as_mut() {
            w.sync_html_departures(&mut p.vehicle.host);
        }
        steps::departure_boards(
            cx.traffic.schedule.as_mut(),
            w,
            traffic,
            cx.duty.duty.as_ref(),
            &*cx.clock.clock,
        );
        cx.perf.profile.add(
            crate::profile_keys::ProfKey::ScriptedBoards,
            __tb.elapsed().as_secs_f64(),
        );
        w.show_help_arrows(r, scene, cx.common.settings.nav_map_arrows);
        let mut times = omsi_scene::ScriptedTimes::default();
        w.set_fireworks(cx.common.settings.fireworks());
        // (OMSI_SIM_THREAD: what the scripts made during the last picture is shown now,
        // and their next step is made with this one's, see `sim_thread`)
        if cx.traffic.pipeline.take_scenery_stepped() {
            w.scenery_apply(
                cx.world.scenery.outputs(),
                r,
                scene,
                dt,
                cam.position,
                cx.sound.audio.as_ref(),
                cx.view.cam.heard_inside,
                &mut times,
            );
        }
        if cx.traffic.pipeline.takes_scenery(traffic.map(|t| &t.sim)) {
            let inputs = w.scenery_prepare(
                &mut *cx.world.scenery,
                cam.position,
                daylight.daylight_sum,
                &mut times,
            );
            cx.traffic.pipeline.owe_scenery(move |s, phase_of| {
                s.step(
                    dt,
                    &inputs.as_inputs(phase_of),
                    &mut omsi_sim::scenery::StepTimes::default(),
                );
            });
            // (the lamps' scripts stay here: their sounds every frame, as update_scripted plays them)
            w.lamp_sounds(
                &mut cx.world.scenery.lamps,
                cam.position,
                cx.sound.audio.as_ref(),
                cx.view.cam.heard_inside,
                &mut times,
            );
        } else {
            w.update_scripted(
                &mut *cx.world.scenery,
                r,
                scene,
                dt,
                cam.position,
                daylight.daylight_sum,
                &phase,
                cx.sound.audio.as_ref(),
                cx.view.cam.heard_inside,
                &mut times,
            );
        }
        if omsi_cfg::flags::OMSI_PROFILE.is_set() {
            use crate::profile_keys::ProfKey as K;
            for (k, v) in [
                (K::ScriptedLock, times.lock),
                (K::ScriptedInputs, times.inputs),
                (K::ScriptedScripts, times.scripts),
                (K::ScriptedApply, times.apply),
                (K::ScriptedTextures, times.textures),
                (K::ScriptedLamps, times.lamps),
            ] {
                cx.perf.profile.add(k, v);
            }
        }
    }
}

#[cfg(test)]
#[path = "surroundings_tests.rs"]
mod tests;

/// A plugin's light as the scene lights it.
/// The plugins' own lights (`omsi.light`).
fn plugin_lights(
    scene: &mut omsi_render::Scene,
    hub: &omsi_plugin::api::runtime::Hub,
    bus: Option<&omsi_sim::vehicle::VehicleInstance>,
) {
    let v = hub.visuals.borrow();
    let lights: Vec<omsi_scene::plugin_meshes::Light> =
        v.lights.values().map(scene_light).collect();
    omsi_scene::plugin_meshes::push_lights(scene, lights.iter(), bus);
}

/// The flashes of the speed cameras that have just fired.
fn camera_flashes(
    scene: &mut omsi_render::Scene,
    flashes: &[omsi_sim::ai_traffic::speed_cameras::CameraFlash],
) {
    for f in flashes {
        scene.coronas.push(omsi_render::Corona {
            position: f.pos,
            size: 0.75 * (0.4 + 0.6 * f.intensity),
            color: f.color,
            brightness: 2.0 * f.intensity,
            z_offset: 0.6,
            ..Default::default()
        });
        scene.lights.push(omsi_render::PointLight {
            position: f.pos,
            radius: 18.0,
            color: f.color,
            intensity: 8.0 * f.intensity,
            flash: true,
            ..Default::default()
        });
    }
}

fn scene_light(l: &omsi_plugin::api::visuals::PluginLight) -> omsi_scene::plugin_meshes::Light {
    omsi_scene::plugin_meshes::Light {
        pos: l.pos,
        radius: l.radius,
        color: l.color,
        intensity: l.intensity,
        direction: l.direction,
        cone: l.cone,
        on_bus: l.frame == omsi_plugin::api::visuals::LightFrame::Bus,
    }
}

/// The passengers' knocking on the shut door of the player's bus (#4986), where they stand.
fn play_knocks(humans: Option<&mut crate::humans::Humans>, a: &omsi_audio::AudioEngine, gain: f32) {
    use omsi_audio::recorded::{self, Sound};
    for at in humans.map(|h| h.take_knocks()).unwrap_or_default() {
        let params = omsi_audio::VoiceParams {
            gain,
            position: Some(omsi_audio::place::near(at)),
            range: 3.0,
            ..Default::default()
        };
        if let Some(clip) = recorded::next_of(recorded::all(Sound::Knock)) {
            a.play(clip, params);
        }
    }
}

/// The player's bus scraping along something, as long as it marks the bodywork: louder and
/// higher the faster it slides.
fn play_scrape(cx: &mut LightsCx) {
    let Some(a) = cx.sound.audio.as_ref() else {
        return;
    };
    let playing = &mut cx.sound.scrape;
    let rubbing = (cx.player.player.as_ref())
        .filter(|_| !*cx.clock.paused)
        .and_then(|p| p.vehicle.rubbing());
    let Some((at, speed)) = rubbing else {
        if let Some(voice) = playing.take() {
            a.stop(voice);
        }
        return;
    };
    let fast = (speed / 8.0).min(1.0);
    let params = omsi_audio::VoiceParams {
        gain: cx.common.settings.vol_own_bus * (0.4 + 0.6 * fast),
        pitch: 0.85 + 0.3 * fast,
        looping: true,
        position: Some(omsi_audio::place::near(at)),
        ..Default::default()
    }
    .in_the_cab(cx.view.cam.in_cab);
    match *playing {
        Some(voice) if a.is_playing(voice) => a.set_params(voice, params),
        _ => {
            use omsi_audio::recorded::{Sound, all};
            *playing = Some(a.play_from_random_place(all(Sound::Scrape)[0].clone(), params));
        }
    }
}

/// The glass of the player's bus cracking where it was hit, louder the harder.
fn play_glass(cx: &mut LightsCx) {
    use omsi_audio::recorded::{Sound, all, next_of};
    let crack = (cx.player.player.as_mut()).and_then(|p| p.vehicle.take_glass_crack());
    let (Some((at, energy)), Some(a)) = (crack, cx.sound.audio.as_ref()) else {
        return;
    };
    if let Some(clip) = next_of(all(Sound::Glass)) {
        let hard = (energy / 150_000.0).min(1.0);
        let params = omsi_audio::VoiceParams {
            gain: cx.common.settings.vol_own_bus * (0.6 + 0.4 * hard),
            position: Some(omsi_audio::place::near(at)),
            ..Default::default()
        };
        a.play(clip, params.in_the_cab(cx.view.cam.in_cab));
    }
}

/// The riders of the player's bus crying out as they fall, wherever the bus has taken them.
fn play_cries(
    humans: &mut crate::humans::Humans,
    a: &omsi_audio::AudioEngine,
    playing: &mut Vec<(omsi_audio::VoiceId, u32)>,
    volume: f32,
    in_cab: bool,
) {
    playing.retain(|(voice, speaker)| {
        let who = humans.people.iter().find(|x| x.id == *speaker);
        if let (Some((params, _)), Some(x)) = (a.voice_state(*voice), who) {
            let position = Some(omsi_audio::place::near(x.position + DVec3::Z * 1.4));
            a.set_params(*voice, omsi_audio::VoiceParams { position, ..params });
        }
        a.is_playing(*voice)
    });
    for cry in humans.take_cries() {
        let clip = omsi_audio::cry::out(cry.high, cry.speaker);
        crate::view_sync::people::speak(cry.speaker, &clip);
        let params = omsi_audio::VoiceParams {
            // (the clips are at -13 LUFS: at full gain a cry drowns the bus)
            gain: 0.45 * volume,
            // (no two people sound alike)
            pitch: 0.96 + 0.02 * (cry.speaker % 5) as f32,
            position: Some(omsi_audio::place::near(cry.position)),
            range: 3.0,
            ..Default::default()
        };
        playing.push((a.play(clip, params.in_the_cab(in_cab)), cry.speaker));
    }
}
