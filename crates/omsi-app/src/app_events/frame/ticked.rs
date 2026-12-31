//! The window's frame with the fixed simulation step (`omsi_sim::tick`, 60 ticks a second):
//! what the player does and the frame's housekeeping run once a frame (`FRAME_BEFORE`); the
//! simulation - the traffic, the player's bus with its scripts, the people, the duty, the
//! clock and the weather - runs once per tick, each tick as long as the next (`FRAME_TICK`);
//! then the view of it, the sounds, the LAN, the interface and the picture once a frame again
//! (`FRAME_AFTER`), with the player's bus and the camera drawn between the last two ticks.

use super::stages::{FRAME_AFTER, FRAME_BEFORE, FRAME_TICK, WindowFrame};
use super::*;
use crate::frame_stages::Flow;

pub(crate) struct DrawnPose {
    uid: u64,
    head: super::eyes::Head,
    sim: Vec<omsi_sim::tick::BodyPose>,
    drawn: Vec<omsi_sim::tick::BodyPose>,
    /// Drawn from the replay, whose variables the bus has meanwhile: its looks before.
    replayed: Option<omsi_sim::vehicle::Looks>,
}

impl App {
    /// One frame of the window (see the module's notes).
    pub(super) fn frame_ticked(&mut self, event_loop: &ActiveEventLoop) -> anyhow::Result<()> {
        self.eyes_back_to_sim();
        let mut frame = WindowFrame::new(self, event_loop);
        if crate::frame_stages::run(&mut frame, FRAME_BEFORE)? == Flow::Stop {
            return Ok(());
        }
        let frame_dt = frame.frame_dt();
        let ft = &mut frame.app().fixed_tick;
        let tick_dt = ft.step.dt();
        let ticks = ft.step.advance(frame_dt);
        for k in 0..ticks.n {
            let app = frame.app();
            app.fixed_tick.enter_tick(k, ticks.n);
            if k + 1 == ticks.n {
                app.fixed_tick
                    .remember(app.player.as_ref().map(|p| &p.vehicle));
                app.remember_eyes();
            }
            frame.set_tick_dt(Some(tick_dt));
            frame.set_ticks(ticks.n);
            let flow = crate::frame_stages::run(&mut frame, FRAME_TICK);
            frame.set_tick_dt(None);
            flow?;
        }
        // the daylight of the last tick (of the frame before, when this one had none)
        let daylight = match frame.daylight() {
            Some(d) => d,
            None => {
                let app = frame.app();
                app.fixed_tick.daylight().unwrap_or_else(|| {
                    omsi_sim::Daylight::compute_with_location(
                        &app.clock,
                        app.session.envir.as_ref(),
                        app.session.sky.metar_sun.coordinates(),
                    )
                })
            }
        };
        frame.set_daylight(daylight);
        frame.app().fixed_tick.frame_done(ticks, daylight);
        crate::frame_stages::run(&mut frame, FRAME_AFTER)?;
        Ok(())
    }

    /// The player's bus as the frame shows it (`FRAME_AFTER`): between its last two ticks,
    /// into the scene and under the camera, then back where the simulation has it.
    pub(super) fn frame_player_view(&mut self, dt: f32) {
        self.frame_replay();
        self.ride_button_frame();
        self.note_followed();
        // a walker stepping into or out of the bus hears its cab by degrees
        let walker = self.foot_sound_amount(dt);
        omsi_audio::soundset::set_cab_amount(walker);
        if self.player.is_none() || self.renderer.is_none() || self.scene.is_none() {
            return;
        }
        let sim = self.player_to_drawn_pose();
        self.cam.free_ride.drawn = self.player.as_ref().map(|p| super::view_keys::pose_of(p));
        let parts = self
            .player
            .as_mut()
            // (a replay's parts are where its own variables have them)
            .filter(|_| sim.as_ref().is_some_and(|d| d.replayed.is_none()))
            .map(|p| self.fixed_tick.parts_to_drawn(&mut p.vehicle));
        super::driving::player_to_scene(super::driving::PlayerToSceneCx::of(&mut self.parts()), dt);
        if let (Some(p), Some(parts)) = (self.player.as_mut(), parts) {
            omsi_sim::tick::SimTicks::parts_back(&mut p.vehicle, parts);
        }
        self.frame_view_camera(dt);
        self.player_back_to_sim_pose(sim);
        self.frame_player_hover();
    }

    pub(crate) fn player_to_drawn_pose(&mut self) -> Option<DrawnPose> {
        if let (Some(p), Some(s)) = (self.player.as_mut(), self.cam.replay.showing.as_mut()) {
            // (paused: the head is where it was)
            let head = self.cam.eyes.head_to_drawn(p, 1.0);
            let (view, v) = (&mut s.view, &mut p.vehicle);
            if view.vars.len() != v.state.vars.len() || view.bus.is_empty() {
                return None;
            }
            let sim = omsi_sim::tick::poses_of(v);
            omsi_sim::tick::put(v, &view.bus);
            std::mem::swap(&mut v.state.vars, &mut view.vars);
            return Some(DrawnPose {
                uid: p.uid,
                head,
                sim,
                drawn: omsi_sim::tick::poses_of(v),
                replayed: Some(v.look_of_vars()),
            });
        }
        let p = self.player.as_mut().filter(|_| !self.paused)?;
        let (sim, drawn) = self.fixed_tick.to_drawn(&mut p.vehicle)?;
        Some(DrawnPose {
            uid: p.uid,
            head: self.cam.eyes.head_to_drawn(p, self.fixed_tick.alpha()),
            sim,
            drawn,
            replayed: None,
        })
    }

    pub(super) fn traffic_drawn_behind(&self) -> f32 {
        if self.paused {
            0.0
        } else {
            self.pipeline.traffic_behind(self.fixed_tick.behind())
        }
    }

    /// As `traffic_drawn_behind`, and under 0 while ticks are still to be made up.
    pub(crate) fn traffic_time_behind(&self) -> f32 {
        if self.paused {
            0.0
        } else {
            self.pipeline.traffic_behind(self.fixed_tick.behind_time())
        }
    }

    pub(crate) fn player_back_to_sim_pose(&mut self, pose: Option<DrawnPose>) {
        let Some(p) = self.player.as_mut() else {
            return;
        };
        let Some(d) = pose.filter(|d| d.uid == p.uid) else {
            return;
        };
        d.head.back(p);
        if omsi_sim::tick::poses_of(&p.vehicle) == d.drawn {
            omsi_sim::tick::put(&mut p.vehicle, &d.sim);
        }
        if let (Some(looks), Some(s)) = (d.replayed, self.cam.replay.showing.as_mut()) {
            p.vehicle.looks_back(looks);
            std::mem::swap(&mut p.vehicle.state.vars, &mut s.view.vars);
        }
    }
}
