//! The navigator's spoken directions (#5343): `omsi_navigator::directions` says when, the
//! system's voice (`omsi_audio::speech`) says it, at the volume of `vol_directions` (0: off).

use super::*;
use omsi_audio::speech::{Speaker, Spoken};
use omsi_navigator::directions::Direction;
use omsi_ui::i18n::{language, tr_fill};
use omsi_ui::tr;
use std::sync::Arc;

/// A word that could not be said for this long (s) is not said at all: it is too late.
const TOO_LATE: f32 = 4.0;

#[derive(Default)]
pub(crate) struct SpokenDirections {
    speaker: Option<Speaker>,
    /// Asked for a speaker already, and told that there is no voice.
    asked: bool,
    told: bool,
    /// The one to be said, and since when (s).
    next: Option<(Arc<omsi_audio::Clip>, f32)>,
}

fn words(d: Direction) -> String {
    let (dir, metres, exit) = match d {
        Direction::Stop { right: true } => return tr("Your stop is on the right").into_owned(),
        Direction::Stop { right: false } => return tr("Your stop is on the left").into_owned(),
        Direction::Turn { dir, metres, exit } => (dir, metres, exit),
    };
    let far = metres.map(|m| crate::units::Units::now().distance(m));
    match (exit, far, dir) {
        (Some(n), Some(far), _) => tr_fill(
            "In {distance}, take exit {number} at the roundabout",
            &[("{distance}", &far), ("{number}", &n)],
        ),
        (Some(n), None, _) => tr_fill("At the roundabout, take exit {number}", &[("{number}", &n)]),
        (None, Some(far), -1) => tr_fill("In {distance}, turn left", &[("{distance}", &far)]),
        (None, Some(far), 1) => tr_fill("In {distance}, turn right", &[("{distance}", &far)]),
        (None, Some(far), _) => tr_fill("In {distance}, turn round", &[("{distance}", &far)]),
        (None, None, -1) => tr("Turn left now").into_owned(),
        (None, None, 1) => tr("Turn right now").into_owned(),
        (None, None, _) => tr("Turn round now").into_owned(),
    }
}

impl App {
    /// Once a frame, after the navigator's.
    pub(crate) fn step_directions(&mut self, dt: f32) {
        let volume = self.settings.vol_directions;
        let state = &mut self.menus.game_panels.directions;
        let (Some(nav), Some(audio)) = (self.menus.navigator.as_mut(), self.sound.audio.as_ref())
        else {
            return;
        };
        let bus = self.player.as_ref();
        let driving = bus.filter(|_| self.session.on_foot.is_none() && !self.paused);
        let Some(p) = driving.filter(|_| volume > 0.0) else {
            nav.spoken = false;
            state.next = None;
            return;
        };
        if !state.asked {
            state.asked = true;
            state.speaker = Speaker::new();
        }
        nav.spoken = state.speaker.is_some();
        let Some(speaker) = state.speaker.as_ref() else {
            state.next = None;
            return;
        };
        let traffic = self.session.traffic.as_ref().map(|t| &t.net);
        let said = nav.take_direction(traffic, p.vehicle.physics.velocity_kmh());
        if let Some(d) = said {
            speaker.say(words(d), &language());
        }
        match speaker.take() {
            Some(Spoken::Clip(c)) => state.next = Some((c, 0.0)),
            Some(Spoken::NoVoice) if !state.told => {
                state.told = true;
                let text = tr("Windows has no voice for this language: no spoken directions");
                self.service_msg = Some((text.into_owned(), 8.0));
            }
            _ => {}
        }
        // (quiet while the bus announces a stop)
        let announcing = p.sounds.as_ref().is_some_and(|s| s.announcing(audio));
        match state.next.take() {
            Some((clip, _)) if !announcing => {
                let params = omsi_audio::VoiceParams {
                    gain: volume,
                    ..Default::default()
                };
                audio.play(clip, params);
            }
            Some((clip, since)) if since < TOO_LATE => state.next = Some((clip, since + dt)),
            _ => {}
        }
    }
}
