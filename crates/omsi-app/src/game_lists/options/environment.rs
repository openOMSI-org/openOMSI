use super::*;

pub(super) fn option_set_environment(
    app: &mut App,
    verb: &str,
    arg: &str,
    v: f32,
) -> Option<(&'static str, String)> {
    match verb {
        "ctrl_zone" => {
            app.settings.ctrl_deadzone_axes = omsi_input::controllers::Zones::with(
                &app.settings.ctrl_deadzone_axes,
                arg,
                (v > -0.005).then_some(v),
            );
            Some((
                "ctrl_deadzone_axes",
                app.settings.ctrl_deadzone_axes.clone(),
            ))
        }
        // the clock set directly: the hour or the minute (the seconds stay)
        "hour" | "minute" => {
            if app
                .net
                .lan
                .as_ref()
                .is_some_and(|l| l.role == omsi_net::Role::Client)
            {
                app.service_msg = Some(("In a LAN session the host sets the clock".into(), 3.0));
                return None;
            }
            let t = app.clock.time;
            let (h, m) = (
                ((t / 3600.0) as i64).rem_euclid(24),
                ((t / 60.0) as i64) % 60,
            );
            let (h, m) = if verb == "hour" {
                (v.round() as i64, m)
            } else {
                (h, v.round() as i64)
            };
            let target = (h * 3600 + m * 60) as f64 + t % 60.0;
            app.shift_clock(target - t);
            crate::admin::waiting_people_for_the_time(app);
            None
        }
        // the weather, made by hand (what the preset was stays as it was but for this)
        "visibility" => {
            app.edit_weather(|w| w.fog.0 = v);
            None
        }
        "rain_amt" => {
            app.edit_weather(|w| {
                w.precip[1] = (v * 255.0).round();
                if v > 0.0 && w.precip[0] < 0.5 {
                    w.precip[0] = 1.0;
                }
            });
            None
        }
        "wet" => {
            let mut c = custom_state(app);
            c.road_wetness = v;
            app.set_custom_weather(c);
            None
        }
        "cloud_cover" => {
            // (and the kind the cover stands nearest: the picture the sky is drawn with)
            let v = v.clamp(0.0, 1.0);
            app.edit_weather(|w| {
                w.cloud_cover = Some(v);
                w.clouds.0 = CLOUD_KINDS[crate::weather_setup::cloud_kind_nearest(v)]
                    .id
                    .to_string();
                if v <= 0.0 {
                    w.clouds.1 = 0.0;
                }
            });
            None
        }
        "humidity" => {
            let mut c = custom_state(app);
            c.humidity = v;
            app.set_custom_weather(c);
            None
        }
        "temp" => {
            app.edit_weather(|w| w.temp.0 = v);
            None
        }
        "wind_speed" => {
            app.edit_weather(|w| w.wind.1 = v);
            None
        }
        "wind_dir" => {
            app.edit_weather(|w| w.wind.0 = v);
            None
        }
        "nightmap_glow" => {
            app.settings.nightmap_glow = v.clamp(0.0, 4.0);
            Some(("nightmap_glow", app.settings.nightmap_glow.to_string()))
        }
        "ai_recklessness" => {
            app.settings.ai_recklessness = v.round().clamp(0.0, 100.0);
            Some(("ai_recklessness", app.settings.ai_recklessness.to_string()))
        }
        "speed_camera_chance" => {
            app.settings.speed_camera_chance = v.round().clamp(0.0, 100.0);
            if let Some(t) = app.session.traffic.as_mut() {
                t.speed_cameras.mobile_chance = app.settings.speed_camera_chance / 100.0;
            }
            Some((
                "speed_camera_chance",
                app.settings.speed_camera_chance.to_string(),
            ))
        }
        "speed_camera_tolerance" => {
            app.settings.speed_camera_tolerance = v.round().clamp(-1.0, 50.0);
            if let Some(t) = app.session.traffic.as_mut() {
                t.speed_cameras.tolerance_kmh = (app.settings.speed_camera_tolerance >= 0.0)
                    .then_some(app.settings.speed_camera_tolerance);
            }
            Some((
                "speed_camera_tolerance",
                app.settings.speed_camera_tolerance.to_string(),
            ))
        }
        "driving_motion_blur_intensity" => {
            app.settings.driving_motion_blur_intensity = v.clamp(0.0, 1.0);
            Some((
                "driving_motion_blur_intensity",
                app.settings.driving_motion_blur_intensity.to_string(),
            ))
        }
        "vol_announce" => {
            app.settings.vol_announce = (v * 100.0).round() / 100.0;
            Some(("vol_announce", app.settings.vol_announce.to_string()))
        }
        "vol_own_bus" => {
            app.settings.vol_own_bus = (v * 100.0).round() / 100.0;
            Some(("vol_own_bus", app.settings.vol_own_bus.to_string()))
        }
        "vol_wet_road" => {
            app.settings.vol_wet_road = (v * 100.0).round() / 100.0;
            Some(("vol_wet_road", app.settings.vol_wet_road.to_string()))
        }
        "vol_radio" => {
            app.settings.vol_radio = (v * 100.0).round() / 100.0;
            Some(("vol_radio", app.settings.vol_radio.to_string()))
        }
        "vol_directions" => {
            app.settings.vol_directions = (v * 100.0).round() / 100.0;
            Some(("vol_directions", app.settings.vol_directions.to_string()))
        }
        "vol_passengers" => {
            app.settings.vol_passengers = (v * 100.0).round() / 100.0;
            Some(("vol_passengers", app.settings.vol_passengers.to_string()))
        }
        // (these two are percents in the file)
        "ai_reaction" => {
            app.settings.ai_reaction = v.clamp(0.25, 2.0);
            if let Some(t) = app.session.traffic.as_mut() {
                t.reaction_factor = app.settings.ai_reaction;
            }
            Some(("ai_reaction", format!("{:.0}", v * 100.0)))
        }
        "ai_honk_factor" => {
            app.settings.ai_honk_factor = v.clamp(0.25, 4.0);
            if let Some(t) = app.session.traffic.as_mut() {
                t.honk_factor = app.settings.ai_honk_factor;
            }
            Some(("ai_honk_factor", format!("{:.0}", v * 100.0)))
        }
        "nav_size" => {
            app.settings.nav_size = (v * 100.0).round() / 100.0;
            if let Some(n) = app.menus.navigator.as_mut() {
                n.size = app.settings.nav_size;
            }
            Some(("nav_size", app.settings.nav_size.to_string()))
        }
        "touch_pedal_length" => {
            app.settings.touch_pedal_length = (v * 100.0).round() / 100.0;
            Some((
                "touch_pedal_length",
                app.settings.touch_pedal_length.to_string(),
            ))
        }
        "touch_pedal_deadzone" => {
            app.settings.touch_pedal_deadzone = (v * 100.0).round() / 100.0;
            Some((
                "touch_pedal_deadzone",
                app.settings.touch_pedal_deadzone.to_string(),
            ))
        }
        _ => set_graphics_brightness(app, verb, v),
    }
}

/// Switches added after options.rs reached its size cap, read here from `toggle_now`'s last
/// arm.
pub(super) fn toggle_now_more(app: &App, id: &str) -> Option<bool> {
    let s = &app.settings;
    Some(match id {
        "ai_greet" => s.ai_greet,
        "ai_greet_flash" => s.ai_greet_flash,
        "ai_cyclists" => s.ai_cyclists,
        "speed_cameras" => s.speed_cameras,
        "ai_varied_days" => s.ai_varied_days,
        "player_collisions" => s.player_collisions,
        "tyre_dust" => s.tyre_dust,
        "cold_breath" => s.cold_breath,
        "pigeons" => s.pigeons,
        "street_pets" => s.street_pets,
        "bird_flocks" => s.bird_flocks,
        "touch_camera_drag" => s.touch_camera_mode != "arrows",
        "touch_camera_arrows" => s.touch_camera_mode != "drag",
        "touch_camera_return" => s.touch_camera_return,
        "touch_steer_calm" => s.touch_steer_calm,
        "touch_hide_with_pad" => s.touch_hide_with_pad,
        "touch_on_foot_hud" => s.touch_on_foot_hud,
        "rear_door_boarding" => s.rear_door_boarding,
        "pax_conductor" => s.pax_conductor,
        "lan_player_teleport" => s.lan_player_teleport,
        "streamer_mode" => s.streamer_mode,
        "pax_stand_near_stop" => s.pax_stand_near_stop,
        "touch_classic_wheel" => s.touch_hud.classic_wheel,
        "touch_classic_pedals" => s.touch_hud.classic_pedals,
        "metar_sun_sync" => s.metar_sun_sync,
        "notes_tickets_right" => s.notes_tickets_right,
        "notes_change" => s.notes_change,
        "window_frost" => s.window_frost,
        "window_mist" => s.window_mist,
        "windshield_imperfections" => s.windshield_imperfections,
        "hud_safe_area" => s.hud_safe_area,
        "ground_bump" => s.ground_bump,
        "driving_motion_blur" => s.driving_motion_blur,
        _ => return omsi_hud::notes::at(id).map(|at| s.note_topics[at]),
    })
}

/// Switches added after options.rs reached its size cap, set here from `toggle_set`'s last
/// step.
pub(super) fn toggle_set_more(
    app: &mut App,
    id: &str,
    on: bool,
    bit: String,
) -> Option<(&'static str, String)> {
    match id {
        // (at once: the AI's bus comes at its next departure, or goes off the road)
        "extra_bus" => {
            app.settings.extra_bus = on;
            if let Some(s) = app.session.schedule.as_mut() {
                s.sim.set_extra_bus(on);
            }
            Some(("extra_bus", bit))
        }
        "audio_acoustics" => {
            app.settings.audio_acoustics = on;
            Some(("audio_acoustics", bit))
        }
        "ai_greet" => {
            app.settings.ai_greet = on;
            if let Some(t) = app.session.traffic.as_mut() {
                t.drivers_greet = on;
            }
            Some(("ai_greet", bit))
        }
        "ai_greet_flash" => {
            app.settings.ai_greet_flash = on;
            if let Some(t) = app.session.traffic.as_mut() {
                t.greeting_flash.on = on;
            }
            Some(("ai_greet_flash", bit))
        }
        "ai_cyclists" => {
            app.settings.ai_cyclists = on;
            if let Some(t) = app.session.traffic.as_mut() {
                t.cyclists.on = on;
            }
            Some(("ai_cyclists", bit))
        }
        "speed_cameras" => {
            app.settings.speed_cameras = on;
            if let Some(t) = app.session.traffic.as_mut() {
                t.speed_cameras.enabled = on;
            }
            Some(("speed_cameras", bit))
        }
        "ai_varied_days" => {
            app.settings.ai_varied_days = on;
            if let Some(t) = app.session.traffic.as_mut() {
                t.varied_days = on;
            }
            if let Some(h) = app.session.humans.as_mut() {
                h.varied_days = on;
            }
            Some(("ai_varied_days", bit))
        }
        "player_collisions" => {
            app.settings.player_collisions = on;
            Some(("player_collisions", bit))
        }
        "bird_flocks" => {
            app.settings.bird_flocks = on;
            Some(("bird_flocks", bit))
        }
        "street_pets" => {
            app.settings.street_pets = on;
            Some(("street_pets", bit))
        }
        "pigeons" => {
            app.settings.pigeons = on;
            Some(("pigeons", bit))
        }
        "cold_breath" => {
            app.settings.cold_breath = on;
            Some(("cold_breath", bit))
        }
        "tyre_dust" => {
            app.settings.tyre_dust = on;
            Some(("tyre_dust", bit))
        }
        "touch_camera_drag" | "touch_camera_arrows" => {
            let s = &mut app.settings;
            s.touch_camera_mode = match (id, on) {
                ("touch_camera_drag", false) => "arrows",
                ("touch_camera_arrows", false) => "drag",
                ("touch_camera_drag", true) if s.touch_camera_mode == "arrows" => "both",
                ("touch_camera_arrows", true) if s.touch_camera_mode == "drag" => "both",
                _ => return None,
            }
            .into();
            Some(("touch_camera_mode", s.touch_camera_mode.clone()))
        }
        "touch_camera_return" => {
            app.settings.touch_camera_return = on;
            Some(("touch_camera_return", bit))
        }
        "touch_steer_calm" => {
            app.settings.touch_steer_calm = on;
            Some(("touch_steer_calm", bit))
        }
        "touch_hide_with_pad" => {
            app.settings.touch_hide_with_pad = on;
            Some(("touch_hide_with_pad", bit))
        }
        "touch_on_foot_hud" => {
            app.settings.touch_on_foot_hud = on;
            Some(("touch_on_foot_hud", bit))
        }
        "pax_stand_near_stop" => {
            app.settings.pax_stand_near_stop = on;
            (app.session.humans.iter_mut()).for_each(|h| h.stand_near_stop = on);
            Some(("pax_stand_near_stop", bit))
        }
        "lan_player_teleport" => {
            app.settings.lan_player_teleport = on;
            app.tell_teleport_policy();
            Some(("lan_player_teleport", bit))
        }
        "streamer_mode" => {
            app.settings.streamer_mode = on;
            Some(("streamer_mode", bit))
        }
        "rear_door_boarding" => {
            app.settings.rear_door_boarding = on;
            if let Some(h) = app.session.humans.as_mut() {
                h.rear_door_boarding = on;
            }
            Some(("rear_door_boarding", bit))
        }
        "pax_conductor" => {
            app.settings.pax_conductor = on;
            if let Some(h) = app.session.humans.as_mut() {
                h.conductor = on;
            }
            Some(("pax_conductor", bit))
        }
        "touch_classic_wheel" => {
            app.settings.touch_hud.classic_wheel = on;
            Some(("touch_classic_wheel", bit))
        }
        "touch_classic_pedals" => {
            app.settings.touch_hud.classic_pedals = on;
            Some(("touch_classic_pedals", bit))
        }
        "arrow_look_stays" => {
            app.settings.arrow_look_stays = on;
            Some(("arrow_look_stays", bit))
        }
        "departure_check" => {
            app.settings.departure_check = on;
            Some(("departure_check", bit))
        }
        "breakdown_help" => {
            app.settings.breakdown_help = on;
            Some(("breakdown_help", bit))
        }
        "metar_sun_sync" => {
            app.settings.metar_sun_sync = on;
            Some(("metar_sun_sync", bit))
        }
        "mirror_hud_blinkers" => {
            app.settings.mirror_hud_blinkers = on;
            Some(("mirror_hud_blinkers", bit))
        }
        "notes_change" => {
            app.settings.notes_change = on;
            Some(("notes_change", bit))
        }
        "notes_tickets_right" => {
            app.settings.notes_tickets_right = on;
            Some(("notes_tickets_right", bit))
        }
        "window_frost" => {
            app.settings.window_frost = on;
            Some(("window_frost", bit))
        }
        "window_mist" => {
            app.settings.window_mist = on;
            Some(("window_mist", bit))
        }
        "windshield_imperfections" => {
            app.settings.windshield_imperfections = on;
            Some(("windshield_imperfections", bit))
        }
        "moving_tree_shadows" => {
            app.settings.moving_tree_shadows = on;
            Some(("moving_tree_shadows", bit))
        }
        "stars_twinkle" => {
            app.settings.stars_twinkle = on;
            Some(("stars_twinkle", bit))
        }
        "hud_safe_area" => {
            app.settings.hud_safe_area = on;
            Some(("hud_safe_area", bit))
        }
        "ground_bump" => {
            app.settings.ground_bump = on;
            Some(("ground_bump", bit))
        }
        "driving_motion_blur" => {
            app.settings.driving_motion_blur = on;
            Some(("driving_motion_blur", bit))
        }
        _ => {
            let at = omsi_hud::notes::at(id)?;
            app.settings.note_topics[at] = on;
            Some((omsi_hud::notes::KEYS[at], bit))
        }
    }
}

/// Sliders added after options.rs reached its size cap, read here from `option_now`'s last arm
/// (set in `option_set_environment` above).
pub(super) fn option_now_more(app: &App, verb: &str, arg: &str) -> Option<f32> {
    let s = &app.settings;
    Some(match verb {
        // (below nothing: no zone of its own)
        "ctrl_zone" => omsi_input::controllers::Zones::parse(&s.ctrl_deadzone_axes)
            .get(arg)
            .unwrap_or(-0.01),
        "nightmap_glow" => s.nightmap_glow,
        "ai_recklessness" => s.ai_recklessness,
        "speed_camera_chance" => s.speed_camera_chance,
        "speed_camera_tolerance" => s.speed_camera_tolerance,
        "driving_motion_blur_intensity" => s.driving_motion_blur_intensity,
        "vol_announce" => s.vol_announce,
        "vol_own_bus" => s.vol_own_bus,
        "vol_radio" => s.vol_radio,
        "vol_wet_road" => s.vol_wet_road,
        "vol_passengers" => s.vol_passengers,
        "vol_directions" => s.vol_directions,
        "ai_reaction" => s.ai_reaction,
        "ai_honk_factor" => s.ai_honk_factor,
        "nav_size" => app.menus.navigator.as_ref().map_or(s.nav_size, |n| n.size),
        "touch_pedal_length" => s.touch_pedal_length,
        "touch_pedal_deadzone" => s.touch_pedal_deadzone,
        _ => return None,
    })
}

pub(super) fn set_connection_percent(app: &mut App, value: f32) -> Option<(&'static str, String)> {
    if !value.is_finite() {
        return None;
    }
    app.settings.passenger_transfer_percent = value.round().clamp(0.0, 100.0);
    if let Some(humans) = app.session.humans.as_mut() {
        humans.transfer_percent = if app
            .args
            .passenger_connections_allowed(app.net.lan.is_some())
            && app.settings.passenger_connections
        {
            app.settings.passenger_transfer_percent
        } else {
            0.0
        };
    }
    Some((
        "passenger_transfer_percent",
        app.settings.passenger_transfer_percent.to_string(),
    ))
}

/// Live picture sliders; no renderer rebuild is needed.
fn set_graphics_brightness(app: &mut App, verb: &str, v: f32) -> Option<(&'static str, String)> {
    match verb {
        "colour_grade" => {
            app.settings.colour_grade = v.clamp(0.0, 1.0);
            Some(("colour_grade", app.settings.colour_grade.to_string()))
        }
        "colour_saturation" => {
            app.settings.colour_saturation = v.clamp(0.0, 2.0);
            Some((
                "colour_saturation",
                app.settings.colour_saturation.to_string(),
            ))
        }
        "colour_contrast" => {
            app.settings.colour_contrast = v.clamp(0.5, 1.5);
            Some(("colour_contrast", app.settings.colour_contrast.to_string()))
        }
        "tone_mapping" => {
            app.settings.tone_mapping = v.clamp(0.0, 3.0).round();
            Some(("tone_mapping", app.settings.tone_mapping.to_string()))
        }
        "brightness" => {
            app.settings.brightness = v.clamp(0.0, 2.0);
            Some(("brightness", app.settings.brightness.to_string()))
        }
        "road_glare" => {
            app.settings.road_glare = v.clamp(0.0, 2.0);
            Some(("road_glare", app.settings.road_glare.to_string()))
        }
        "traffic_headlights" => {
            app.settings.traffic_headlights = v.clamp(0.0, 2.0);
            Some((
                "traffic_headlights",
                app.settings.traffic_headlights.to_string(),
            ))
        }
        _ => None,
    }
}

/// How far before the stop the approach announcement plays (#4033).
pub(super) fn set_announce_approach(app: &mut App, v: f32) -> Option<(&'static str, String)> {
    app.settings.announce_approach_m = v.clamp(0.0, 1000.0);
    Some((
        "announce_approach_m",
        app.settings.announce_approach_m.to_string(),
    ))
}
