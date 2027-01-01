//! The AI traffic's step in the window's frame.

use super::*;

crate::app::stage_ctx!(
    /// The AI traffic's part of the game.
    TrafficCx {
        reads: [view, clock, weather, people, net, sound, duty],
        writes: [traffic, world, player, gfx, perf]
    }
);

/// The AI traffic: what it needs to know, the timetable's departures, its step, its
/// sound and its pictures.
pub(super) fn traffic(cx: TrafficCx, dt: f32) {
    // (with a triple screen, all of its three panels are in sight)
    let sight = cx
        .view
        .camera
        .as_ref()
        .zip(cx.gfx.gfx.surface.as_ref())
        .and_then(|(c, s)| {
            crate::app_impl::sight_extent(
                cx.common.settings,
                cx.view,
                c,
                (s.config.width, s.config.height),
            )
        });
    if let (Some(t), Some(w), Some(r), Some(scene)) = (
        cx.traffic.traffic.as_mut(),
        cx.world.world.as_ref(),
        cx.gfx.renderer.as_ref(),
        cx.gfx.scene.as_mut(),
    ) {
        let center = cx
            .people
            .on_foot
            .as_ref()
            .map(|f| {
                if f.seat.is_none() && f.inside.is_none() {
                    return f.pos;
                }

                let aboard = cx.people.humans.as_ref().and_then(|h| {
                    let (bus, local) = f
                        .seat
                        .and_then(|(bus, seat)| h.seat_floor(bus, seat).map(|local| (bus, local)))
                        .or(f.inside)?;
                    h.cabin_world(bus, local).map(|(at, _)| at)
                });

                aboard_traffic_center(aboard, f.pos, cx.view.camera.as_ref().map(|c| c.position))
            })
            .or_else(|| cx.player.player.as_ref().map(|p| p.vehicle.position))
            .or_else(|| cx.view.camera.as_ref().map(|c| c.position))
            .unwrap_or(DVec3::ZERO);
        let aspect = cx
            .gfx
            .gfx
            .surface
            .as_ref()
            .map(|s| s.config.width as f64 / s.config.height.max(1) as f64)
            .unwrap_or(16.0 / 9.0);
        let fog = cx
            .weather
            .weather
            .as_ref()
            .map(|w| w.fog.0 as f64)
            .unwrap_or(50000.0);
        follow_obstacles(cx.player.player.as_mut(), w);
        traffic_inputs(
            t,
            cx.view.camera.as_ref(),
            aspect,
            sight,
            fog,
            &*cx.clock.clock,
            cx.people.humans.as_ref(),
            cx.player.player.as_ref(),
            &r.options,
        );
        t.sim.aboard = cx.people.on_foot.as_ref().and_then(|f| f.bus_aboard());
        steps::traffic_day(t, w, &*cx.clock.clock);
        let daylight = omsi_sim::Daylight::compute_with_location(
            &*cx.clock.clock,
            cx.weather.envir.as_ref(),
            cx.weather.sky.metar_sun.coordinates(),
        );
        steps::set_ai_environment(
            t,
            cx.clock.clock,
            daylight,
            cx.weather.weather.as_ref(),
            *cx.weather.wetness,
            *cx.clock.paused,
            cx.common.settings.auto_clutch,
        );
        // The population every 2 s and the timetable's departures on their own clock
        // (every 2 s, every 0.1 s while a backlog of departures waits), never both in
        // one frame: each is a heavy frame of its own. (Together on one clock, a backlog
        // ran the whole population ten times a second; the people's own look-round
        // keeps off these frames too, `traffic_heavy_frame`.)
        *cx.traffic.populate_t -= dt;
        let first = *cx.traffic.first_populate;
        let mut heavy = false;
        if *cx.traffic.populate_t <= 0.0 && !*cx.clock.paused {
            *cx.traffic.populate_t = 2.0;
            heavy = true;
            let __t5 = Instant::now();
            let view = cx.view.camera.as_ref().map(|c| c.forward().as_dvec3());
            t.prefetch = Some(w.vehicle_prefetch(r));
            t.populate_seen(w, center, view);
            t.prefetch = None;
            view_sync::apply_traffic(t, &mut cx.gfx.gfx.sim_view.traffic, w, r, scene);
            // (a timetable's own look, `Schedule::fleet`, does it otherwise)
            if cx.traffic.schedule.is_none() {
                crate::schedule::trim_fleet(w, t, r, scene, Default::default());
            }
            cx.perf.profile.add(
                crate::profile_keys::ProfKey::TrafficPopulate,
                __t5.elapsed().as_secs_f64(),
            );
        }
        // (no AI bus takes the livery of the player's own: #3477 - the traffic's random buses
        // of that file draw another paint, number and plate, the timetable's depot buses
        // leave the player's line of the ailists alone)
        if let Some(p) = cx.player.player.as_ref() {
            let need_traffic = !t
                .sim
                .player_livery
                .as_ref()
                .is_some_and(|l| l.matches(&p.vehicle));
            let need_schedule = cx.traffic.schedule.as_ref().is_some_and(|s| {
                !s.sim
                    .player_bus
                    .as_ref()
                    .is_some_and(|l| l.matches(&p.vehicle))
            });
            if need_traffic || need_schedule {
                let mine = omsi_sim::livery::PlayerLivery::of(&p.vehicle);
                if need_traffic && need_schedule {
                    t.sim.set_player_livery(Some(mine.clone()));
                    if let Some(s) = cx.traffic.schedule.as_mut() {
                        s.sim.set_player_bus(Some(mine));
                    }
                } else if need_traffic {
                    t.sim.set_player_livery(Some(mine));
                } else if let Some(s) = cx.traffic.schedule.as_mut() {
                    s.sim.set_player_bus(Some(mine));
                }
            }
        } else {
            // (on foot there is no own livery to keep out of the AI's draw)
            if t.sim.player_livery.is_some() {
                t.sim.set_player_livery(None);
            }
            if let Some(s) = cx.traffic.schedule.as_mut() {
                if s.sim.player_bus.is_some() {
                    s.sim.set_player_bus(None);
                }
            }
        }
        if let Some(s) = cx.traffic.schedule.as_mut() {
            if let Some(blocks) = s.poll_transit() {
                t.sim.set_blocks(blocks);
            }
            s.tick_t -= dt;
            // (the first look goes with the first population: the trips under way are put
            // out at the start)
            if (first || (s.tick_t <= 0.0 && !heavy)) && !*cx.clock.paused {
                s.tick_t = if s.pending() > 0 { 0.1 } else { 2.0 };
                heavy = true;
                steps::set_keep_clear(t, cx.player.player.as_ref(), &cx.net.remotes);
                // (a LAN host puts the timetable's buses on the road round the others too)
                s.fleet_near = std::iter::once(center)
                    .chain(t.sim.lan_centers.iter().copied())
                    .collect();
                let __t6 = Instant::now();
                cx.gfx.gfx.sim_view.traffic.spread = !first && !t.loading_phase();
                steps::schedule_tick(s, w, t, &mut cx.gfx.gfx.sim_view.traffic, r, scene, first);
                cx.perf.profile.add(
                    crate::profile_keys::ProfKey::TrafficSchedule,
                    __t6.elapsed().as_secs_f64(),
                );
            }
        }
        if heavy {
            *cx.traffic.first_populate = false;
            *cx.traffic.traffic_heavy_frame = true;
        }
        // the AI's lights (and a bus's saloon lamps, which its scripts switch with
        // them): by Omsi.exe's daylight under the weather, below 0.75 (0x7d9128)
        steps::set_ai_daylight(t, daylight);
        let __t2 = Instant::now();
        let rail = cx
            .player
            .player
            .as_ref()
            .and_then(|p| p.rail.as_ref())
            .map(|r| (r.lane, r.along));
        // (OMSI_SIM_THREAD: the step itself is made on the sim thread while the picture is
        // drawn, see `sim_thread`; here the rest of it, on the traffic the last one left)
        crate::trolley_net::Source::prepare_ai(t, w);
        let step_dt = if !*cx.clock.paused && cx.traffic.pipeline.takes_traffic(t) {
            t.scripts_due = true;
            cx.traffic.pipeline.owe_traffic(
                dt,
                cx.player
                    .player
                    .as_ref()
                    .map(crate::traffic_link::player_outline),
            );
            0.0
        } else {
            // (the cars' scripts and animations in the frame's last tick only: their
            // bodies move on in every step, see `TrafficSim::scripts_due`)
            t.scripts_due = cx.clock.fixed_tick.view_due();
            dt
        };
        let capture = cx
            .net
            .lan
            .as_ref()
            .is_some_and(|lan| lan.role == omsi_net::Role::Host);
        for c in &mut t.sim.cars {
            c.vehicle.host.capture_sound_triggers = capture;
        }
        t.table_on = capture;
        let signals = steps::traffic_tick(
            t,
            w,
            &mut *cx.world.scenery,
            step_dt,
            *cx.clock.paused,
            cx.player.player.as_ref(),
            cx.duty.duty.as_ref(),
            &cx.net.remotes,
            &cx.player.placed,
            rail,
        );
        cx.perf
            .profile
            .add(crate::profile_keys::ProfKey::TrafficTickSignals, signals);
        cx.perf.profile.add(
            crate::profile_keys::ProfKey::TrafficTick,
            __t2.elapsed().as_secs_f64(),
        );
        for (k, v) in [
            crate::profile_keys::ProfKey::TrafficTickLanes,
            crate::profile_keys::ProfKey::TrafficTickPlan,
            crate::profile_keys::ProfKey::TrafficTickAi,
        ]
        .into_iter()
        .zip(t.frame_split)
        {
            cx.perf.profile.add(k, v);
        }
        // the options' [no_collision_vehToVeh]: the bus drives through the traffic
        steps::traffic_boxes(
            t,
            cx.player.player.as_mut(),
            cx.common.settings.collision_vehicles,
        );
        // the blind spot the traffic sees beside and behind the bus (#2090)
        steps::blind_spot(t, cx.player.player.as_mut());
        // (the sounds and the picture only in the frame's last tick: the triggers the cars
        // fire wait in them until then, and only the last tick's state is drawn)
        let view_due = cx.clock.fixed_tick.view_due();
        // (riding in an AI bus on foot, standing or seated: that bus is heard and drawn from inside, #1286)
        t.ridden = cx.people.on_foot.as_ref().and_then(|f| f.ridden_ai());
        let __t3 = Instant::now();
        if view_due {
            update_traffic_audio(
                t,
                cx.sound,
                cx.weather,
                cx.view,
                cx.common.settings.vol_ai,
                center,
            );
        }
        cx.perf.profile.add(
            crate::profile_keys::ProfKey::TrafficAudio,
            __t3.elapsed().as_secs_f64(),
        );
        let __t4 = Instant::now();
        t.camera = cx.view.camera.as_ref().map(|c| c.position);
        t.drawn_behind = drawn_behind(
            *cx.clock.paused,
            cx.traffic.pipeline,
            cx.clock.fixed_tick.behind(),
        );
        // the view sync of the traffic: before the player and the people move, as the
        // cars that parked leave the traffic here (see `view_sync`)
        view_sync::sync(
            ViewSync::traffic(t, &mut *cx.world.scenery).world_only(!view_due),
            &mut cx.gfx.gfx.sim_view,
            w,
            r,
            scene,
        );
        cx.perf.profile.add(
            crate::profile_keys::ProfKey::TrafficSync,
            __t4.elapsed().as_secs_f64(),
        );
    }
}

fn update_traffic_audio(
    t: &mut crate::traffic::Traffic,
    sound: &crate::SoundPart,
    weather: &crate::WeatherPart,
    view: &crate::ViewPart,
    vol_ai: f32,
    center: DVec3,
) {
    if let Some(a) = sound.audio.as_ref() {
        let street = weather
            .weather
            .as_ref()
            .map(|w| street_condition(w, *weather.wetness))
            .unwrap_or(0.0);
        // (a walker in the doorway: muffled by as much as the eyes are in, see `on_foot`)
        let muffled = view.cam.in_cab || sound.foot_in.is_some_and(|w| w > 0.0);
        // heard round the camera (the ear), not round the player's bus: a
        // free camera following an AI bus lost its sound 250 m from the bus
        let ear = view.camera.as_ref().map(|c| c.position).unwrap_or(center);
        t.update_audio(
            a,
            ear,
            street,
            muffled || t.ridden.is_some(),
            t.ridden,
            vol_ai,
        );
    } else {
        // (no sound device: nobody takes them)
        for c in &mut t.cars {
            c.vehicle.drop_fired_sounds();
        }
    }
}

fn drawn_behind(paused: bool, pipeline: &crate::sim_thread::Pipeline, behind: f32) -> f32 {
    if paused {
        0.0
    } else {
        pipeline.traffic_behind(behind)
    }
}

fn aboard_traffic_center(aboard: Option<DVec3>, walker: DVec3, camera: Option<DVec3>) -> DVec3 {
    aboard
        .filter(|at| at.is_finite())
        .or_else(|| walker.is_finite().then_some(walker))
        .or(camera)
        .unwrap_or(walker)
}

#[test]
fn aboard_traffic_center_prefers_walker_over_camera() {
    let seat = DVec3::new(100.0, 200.0, 0.0);
    let walker = DVec3::new(150.0, 250.0, 0.0);
    let camera = DVec3::new(5000.0, 5000.0, 0.0);
    let invalid = DVec3::new(f64::NAN, 0.0, 0.0);

    assert_eq!(
        aboard_traffic_center(Some(seat), walker, Some(camera)),
        seat
    );

    assert_eq!(aboard_traffic_center(None, walker, Some(camera)), walker);

    assert_eq!(
        aboard_traffic_center(Some(invalid), walker, Some(camera)),
        walker
    );

    assert_eq!(aboard_traffic_center(None, invalid, Some(camera)), camera);

    assert_eq!(aboard_traffic_center(None, walker, None), walker);
}
