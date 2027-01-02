//! The optional AI in the game: once a frame the director looks at the traffic and the
//! passengers. What they say to the driver is shown like the game's other messages, and what they
//! say to each other is only heard.

use crate::App;
use omsi_ai::config::Config;
use omsi_ai_director::{Director, Scene};
use omsi_ai_voice::{Heard, Hearing, Microphone, Voices};
use omsi_ui::tr;

pub(crate) fn frame(app: &mut App, dt: f32) {
    if app.paused || app.replay_playing().is_some() {
        if let Some(ears) = ears(app) {
            ears.forget();
        }
        return;
    }
    let language = omsi_launcher_lib::language_iso(&app.settings.language);
    if app.integrations.ai.is_none() {
        let config = Config::load();
        app.integrations.voices = Some(Voices::new(&config, language));
        app.integrations.ai = Some(Director::new(config, omsi_lan::game::filter_chat));
    }
    hear(app);
    let (Some(director), Some(voices)) = (&mut app.integrations.ai, &mut app.integrations.voices)
    else {
        return;
    };
    let people = app.session.humans.as_ref().map(|h| &h.sim);
    voices.frame(app.sound.audio.as_ref(), people, app.cam.in_cab);
    director.step(Scene {
        dt,
        traffic: app.session.traffic.as_mut().map(|t| &mut **t),
        people: app.session.humans.as_mut().map(|h| &mut h.sim),
        player: app.player.as_ref().map(|p| p.vehicle.position),
        language,
        aloud: voices.speak(),
    });
    if app.service_msg.is_some() {
        return;
    }
    let off =
        (director.take_failure()).map(|e| (tr("The AI is off for this drive"), e.to_string()));
    let silent = || {
        Some((
            tr("The passengers have no voice"),
            voices.take_failure()?.to_string(),
        ))
    };
    if let Some((what, why)) = off.or_else(silent) {
        app.service_msg = Some((format!("{what}: {}", tr(&why)), 8.0));
    } else if let Some(line) = (app.session.humans.as_mut()).and_then(|h| h.talk.take_line()) {
        voices.say(&line, language);
        if line.to_driver {
            let text = format!("{}: {}", tr("A passenger to you"), line.text);
            app.service_msg = Some((text, line.seconds()));
        }
    }
}

/// Whether the riders of the player's bus hear and answer what the driver says.
pub(crate) fn listens(app: &App) -> bool {
    app.player.is_some() && app.integrations.ai.as_ref().is_some_and(Director::listens)
}

fn ears(app: &mut App) -> Option<&mut omsi_ai_voice::Ears> {
    app.integrations.voices.as_mut()?.ears.as_mut()
}

/// What the microphone does; None when the player has not chosen to speak by voice.
pub(crate) fn hearing(app: &App) -> Option<Hearing> {
    Some(app.integrations.voices.as_ref()?.ears.as_ref()?.hearing())
}

/// The driver begins to speak into the microphone, or ends with the button pressed again. With
/// the key (`held`) they end when they let it go.
pub(crate) fn listen(app: &mut App, held: bool) {
    let microphone = Microphone {
        device: app.settings.voice_input_device.clone(),
        gain: app.settings.voice_mic_gain,
    };
    let language = omsi_launcher_lib::language_iso(&app.settings.language);
    match ears(app) {
        Some(ears) if ears.hearing() == Hearing::Nothing => {
            ears.held = held;
            ears.begin(microphone, language);
        }
        Some(ears) => ears.end(),
        None => {
            let off = tr("Speaking by voice is off: switch it on in the launcher").into_owned();
            app.service_msg = Some((off, 4.0));
        }
    }
}

fn hear(app: &mut App) {
    let key = app.settings.shortcuts.chord("speak_voice").map(|c| c.scan);
    let pressed = (app.input.keys.iter()).any(|k| key == crate::keys::dik_code(*k));
    let Some(heard) = ears(app).and_then(|e| e.step(pressed)) else {
        return;
    };
    app.service_msg = Some(match heard {
        Heard::Note(text, secs) => (tr(text).into_owned(), secs),
        Heard::Failed(e) => (tr(&e.to_string()).into_owned(), 5.0),
        Heard::Words(words) => {
            app.menus.game_panels.speak = None;
            app.service_msg = Some((format!("\"{words}\""), 2.5));
            return crate::game_panels::speak::say(app, &words);
        }
    });
}
