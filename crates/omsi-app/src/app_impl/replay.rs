//! The replay (#902): the last minutes of the drive shown again over the paused game. The
//! simulation stays where it is; only what is drawn is put where it stood
//! (`App::player_to_drawn_pose`, `TrafficSim::show_between_at`).

use super::*;
use omsi_sim::replay::{Recorder, View};

/// How far the arrow keys go (s).
const SKIP: f64 = 5.0;

#[derive(Default)]
pub(crate) struct Replay {
    recorder: Recorder,
    pub(crate) showing: Option<Showing>,
}

pub(crate) struct Showing {
    /// The moment shown, in the recording's time (s).
    at: f64,
    playing: bool,
    /// When it was moved on last (the paused game's own time stands still).
    moved: std::time::Instant,
    /// What it was before: the game paused, the view.
    was_paused: bool,
    was_view: String,
    pub(crate) view: View,
}

impl App {
    /// The replay's key: the drive from its recorded beginning on.
    pub(crate) fn start_replay(&mut self) {
        let text = if self.net.lan.is_some() {
            "A LAN session cannot be paused"
        } else if self.player.is_none() || self.session.on_foot.is_some() {
            "The replay needs a bus with you at the wheel"
        } else if let Some((from, _)) = self.cam.replay.recorder.span() {
            self.release_vehicle_keys();
            let was_view = self.view.clone();
            if was_view == "driver" {
                self.view = "outside".into();
            }
            self.cam.replay.showing = Some(Showing {
                at: from,
                playing: true,
                moved: std::time::Instant::now(),
                was_paused: std::mem::replace(&mut self.paused, true),
                was_view,
                view: View::default(),
            });
            return;
        } else {
            "Nothing recorded yet"
        };
        self.service_msg = Some((omsi_ui::tr(text).into_owned(), 3.0));
    }

    fn end_replay(&mut self) {
        let Some(s) = self.cam.replay.showing.take() else {
            return;
        };
        self.paused = s.was_paused;
        self.view = s.was_view;
        self.service_msg = None;
        if let Some(t) = self.session.traffic.as_mut() {
            t.sim.replayed.clear();
        }
    }

    /// The replay has the keys: Esc ends it, Space holds it, the arrows go back and on. The
    /// view keys stay the game's.
    pub(crate) fn replay_key(&mut self, code: KeyCode, pressed: bool, repeat: bool) -> bool {
        let Some(s) = self.cam.replay.showing.as_mut() else {
            return false;
        };
        if matches!(
            code,
            KeyCode::F1 | KeyCode::F2 | KeyCode::F3 | KeyCode::F4 | KeyCode::F12
        ) {
            return false;
        }
        match code {
            _ if !pressed => {}
            KeyCode::ArrowLeft => s.at -= SKIP,
            KeyCode::ArrowRight => s.at += SKIP,
            KeyCode::Space if !repeat => s.playing = !s.playing,
            KeyCode::Escape if !repeat => self.end_replay(),
            _ => {}
        }
        true
    }

    /// Once a frame, before the bus is drawn: another shot of the drive, or the replay's
    /// next moment. Nothing is recorded while the replay has no key.
    pub(crate) fn frame_replay(&mut self) {
        let replay = &mut self.cam.replay;
        if self.player.is_none() || self.net.lan.is_some() {
            replay.recorder.clear();
            self.end_replay();
            return;
        }
        let Some(s) = replay.showing.as_mut() else {
            if self.settings.shortcuts.chord("replay").is_none() {
                replay.recorder.clear();
            } else if let (false, Some(p)) = (self.paused, self.player.as_ref()) {
                let traffic = self.session.traffic.as_ref().map(|t| &t.sim);
                let (t, _) = self.fixed_tick.sim_time();
                replay.recorder.take(t, p.uid, &p.vehicle, traffic);
            }
            return;
        };
        self.paused = true;
        let passed = s.moved.elapsed().as_secs_f64();
        s.moved = std::time::Instant::now();
        if s.playing {
            s.at += passed;
        }
        let Some((from, to)) = replay.recorder.span() else {
            self.end_replay();
            return;
        };
        s.at = s.at.clamp(from, to);
        let Some(view) = replay.recorder.at(s.at) else {
            return;
        };
        s.view = view;
        if let Some(t) = self.session.traffic.as_mut() {
            t.sim.replayed.clone_from(&s.view.cars);
        }
        let ago = (to - s.at).round() as i64;
        let ago = format!("{}:{:02}", ago / 60, ago % 60);
        let text = omsi_ui::i18n::tr_fill(
            "Replay: {time} ago (Space: hold, arrows: 5 s, Esc: end)",
            &[("{time}", &ago)],
        );
        self.service_msg = Some((text, 0.5));
    }
}
