//! The replay (#902): the last minutes of the drive shown again over the paused game. The
//! simulation stays where it is; only what is drawn is put where it stood
//! (`App::player_to_drawn_pose`, `TrafficSim::show_between_at`).

use super::*;
use crate::ui::{Notice, NoticeKind};
use omsi_sim::replay::{Recorder, View};

/// How far the arrow keys go (s).
const SKIP: f64 = 5.0;

#[derive(Default)]
pub(crate) struct Replay {
    pub(super) recorder: Recorder,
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
    /// Another drive's recording, from a file, and its cars' ids (#5346).
    saved: Option<(Recorder, Vec<u64>)>,
    /// Its line on the screen.
    said: String,
    pub(crate) view: View,
}

impl App {
    /// The replay's key: the drive from its recorded beginning on.
    pub(crate) fn start_replay(&mut self) {
        let text = if let Some(why) = self.no_replay() {
            why
        } else if self.cam.replay.recorder.span().is_some() {
            return self.show_replay(None, true);
        } else {
            "Nothing recorded yet"
        };
        self.service_msg = Some((omsi_ui::i18n::tr_fill(text, &[]), 3.0));
    }

    /// Why nothing can be shown again now.
    pub(super) fn no_replay(&self) -> Option<&'static str> {
        if self.net.lan.is_some() {
            Some("A LAN session cannot be paused")
        } else if self.player.is_none() || self.session.on_foot.is_some() {
            Some("The replay needs a bus with you at the wheel")
        } else {
            None
        }
    }

    /// Shows the drive's recording, or a `saved` one, from its beginning.
    pub(super) fn show_replay(&mut self, saved: Option<(Recorder, Vec<u64>)>, playing: bool) {
        self.end_replay();
        let shown = saved.as_ref().map_or(&self.cam.replay.recorder, |s| &s.0);
        let Some((from, _)) = shown.span() else {
            return;
        };
        self.release_vehicle_keys();
        let was_view = self.view.clone();
        if was_view == "driver" {
            self.view = "outside".into();
        }
        if let Some(t) = self.session.traffic.as_mut() {
            t.sim.replayed_only = saved.is_some();
        }
        self.cam.replay.showing = Some(Showing {
            at: from,
            playing,
            moved: std::time::Instant::now(),
            was_paused: std::mem::replace(&mut self.paused, true),
            was_view,
            saved,
            said: String::new(),
            view: View::default(),
        });
    }

    /// Whether a replay is currently shown (`Some(playing)`).
    pub(crate) fn replay_playing(&self) -> Option<bool> {
        self.cam.replay.showing.as_ref().map(|s| s.playing)
    }

    /// Holds or resumes the replay currently shown.
    pub(crate) fn toggle_replay_playing(&mut self) {
        if let Some(s) = self.cam.replay.showing.as_mut() {
            s.playing = !s.playing;
            s.moved = std::time::Instant::now();
        }
    }

    pub(crate) fn end_replay(&mut self) {
        self.menus.game_panels.replay = None;
        let Some(s) = self.cam.replay.showing.take() else {
            return;
        };
        self.paused = s.was_paused;
        self.view = s.was_view;
        self.menus.notices.retain(|n| n.text != s.said);
        if let Some(t) = self.session.traffic.as_mut() {
            t.sim.replayed.clear();
        }
        if let Some((_, cars)) = s.saved {
            self.take_replay_cars(&cars);
        }
    }

    /// The replay has the keys: Esc ends it, Space holds it, the arrows go back and on,
    /// S saves it. The view keys stay the game's.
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
        // (Ctrl and Shift of its own key are let go here: still held for the game, they made
        // F1 to F4 other keys)
        if !pressed {
            self.input.keys.remove(&code);
        } else if keys::is_modifier(code) {
            self.input.keys.insert(code);
        }
        match code {
            _ if !pressed => {}
            KeyCode::ArrowLeft => s.at -= SKIP,
            KeyCode::ArrowRight => s.at += SKIP,
            KeyCode::Space if !repeat => {
                s.playing = !s.playing;
                s.moved = std::time::Instant::now();
            }
            KeyCode::KeyS if !repeat && s.saved.is_none() => self.save_replay(),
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
        let shown = s.saved.as_ref().map_or(&replay.recorder, |s| &s.0);
        let Some((from, to)) = shown.span() else {
            self.end_replay();
            return;
        };
        s.at = s.at.clamp(from, to);
        let Some(view) = shown.at(s.at) else {
            return;
        };
        s.view = view;
        if let Some(t) = self.session.traffic.as_mut() {
            t.sim.replayed.clone_from(&s.view.cars);
        }
        let ago = (to - s.at).round() as i64;
        let ago = format!("{}:{:02}", ago / 60, ago % 60);
        let mut text = omsi_ui::i18n::tr_fill(
            "Replay: {time} ago (Space: hold, arrows: 5 s, Esc: end)",
            &[("{time}", &ago)],
        );
        if s.saved.is_none() {
            text = format!("{text}  |  {}", omsi_ui::tr("S: save this replay"));
        }
        // (one line that counts, not a new one every second)
        let notices = &mut self.menus.notices;
        if let Some(n) = notices.iter_mut().find(|n| n.text == s.said) {
            n.total += 1.0 - n.left;
            n.left = 1.0;
            n.text.clone_from(&text);
        } else {
            let mut n = Notice::new(NoticeKind::Info, text.clone());
            (n.left, n.total) = (1.0, 1.0);
            crate::ui::push_notice(notices, n);
        }
        s.said = text;
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(crate) fn app_with_a_recording() -> App {
        let mut app = crate::assemble_app(
            <crate::cli::Args as clap::Parser>::parse_from(["openomsi"]),
            Default::default(),
        );
        let vehicle = crate::schedule::tests::script_test_vehicle("{end}\n", "hits\n", "");
        let p = crate::spawn::test_player(vehicle, Vec::new());
        for t in [0.0, 10.0] {
            app.cam.replay.recorder.take(t, p.uid, &p.vehicle, None);
        }
        app.player = Some(p);
        app
    }

    #[test]
    fn the_keys_that_started_it_are_let_go() {
        let mut app = app_with_a_recording();
        for k in [KeyCode::ControlLeft, KeyCode::ShiftLeft, KeyCode::KeyR] {
            app.input.keys.insert(k);
        }
        app.start_replay();
        for k in [KeyCode::KeyR, KeyCode::ShiftLeft, KeyCode::ControlLeft] {
            assert!(app.replay_key(k, false, false));
        }
        assert!(app.input.keys.is_empty());
        assert!(!app.replay_key(KeyCode::F1, true, false));
    }

    #[test]
    fn its_line_counts_and_goes_with_it() {
        let mut app = app_with_a_recording();
        app.start_replay();
        app.frame_replay();
        assert!(app.paused && app.menus.notices[0].text.contains("0:10"));
        app.replay_key(KeyCode::Space, true, false);
        app.replay_key(KeyCode::ArrowRight, true, false);
        app.frame_replay();
        assert_eq!(app.menus.notices.len(), 1);
        assert!(app.menus.notices[0].text.contains("0:05"));
        app.replay_key(KeyCode::Escape, true, false);
        assert!(!app.paused && app.menus.notices.is_empty());
    }

    #[test]
    fn playback_controls_toggle_and_end_the_replay() {
        let mut app = app_with_a_recording();
        assert_eq!(app.replay_playing(), None);
        app.show_replay(None, false);
        app.frame_replay();
        assert_eq!(app.replay_playing(), Some(false));
        app.toggle_replay_playing();
        assert_eq!(app.replay_playing(), Some(true));
        app.end_replay();
        assert_eq!(app.replay_playing(), None);
        assert!(!app.paused && app.menus.notices.is_empty());
    }
}
