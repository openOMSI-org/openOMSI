//! The optional AI in the game: once a frame the director looks at the traffic and the
//! passengers, and what somebody aboard says is shown like the game's other messages.

use crate::App;
use omsi_ai::config::Config;
use omsi_ai_director::{Director, Scene};
use omsi_ui::tr;

pub(crate) fn frame(app: &mut App, dt: f32) {
    if app.paused || app.replay_playing().is_some() {
        return;
    }
    let director = (app.integrations.ai)
        .get_or_insert_with(|| Director::new(Config::load(), omsi_lan::game::filter_chat));
    director.step(Scene {
        dt,
        traffic: app.session.traffic.as_mut().map(|t| &mut **t),
        people: app.session.humans.as_mut().map(|h| &mut h.sim),
        player: app.player.as_ref().map(|p| p.vehicle.position),
        language: omsi_launcher_lib::language_iso(&app.settings.language),
    });
    if app.service_msg.is_some() {
        return;
    }
    if let Some(e) = director.take_failure() {
        let why = e.to_string();
        let text = format!("{}: {}", tr("The AI is off for this drive"), tr(&why));
        app.service_msg = Some((text, 8.0));
    } else if let Some(line) = (app.session.humans.as_mut()).and_then(|h| h.talk.take_line()) {
        let who = if line.to_driver {
            tr("A passenger to you")
        } else {
            tr("Passenger")
        };
        let secs = 2.5 + line.text.chars().count() as f32 * 0.05;
        app.service_msg = Some((format!("{who}: {}", line.text), secs));
    }
}

/// Whether the riders of the player's bus hear and answer what the driver says.
pub(crate) fn listens(app: &App) -> bool {
    app.player.is_some() && app.integrations.ai.as_ref().is_some_and(Director::listens)
}
