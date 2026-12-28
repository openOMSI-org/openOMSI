//! What a note on the screen is about: each topic has its own switch.

use crate::ui::NoticeKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Topic {
    Weather,
    View,
    Controls,
    Passengers,
    Accidents,
    Online,
    Alerts,
    HowTo,
    Other,
    Plugins,
    Server,
}

/// The settings' keys, in the order of [`Topic`].
pub(crate) const KEYS: [&str; 11] = [
    "notes_weather",
    "notes_view",
    "notes_controls",
    "notes_passengers",
    "notes_accidents",
    "notes_online",
    "notes_alerts",
    "notes_howto",
    "notes_other",
    "notes_plugins",
    "notes_server",
];

pub(crate) fn at(key: &str) -> Option<usize> {
    KEYS.iter().position(|k| *k == key)
}

const PASSENGER: &str = "passenger: ";
const PLUGIN: &str = "plugin: ";

/// Texts of any wording, told apart by what [`omsi_ui::i18n::english`] gives for them.
pub(crate) fn from_passenger(text: String) -> String {
    let english = format!("{PASSENGER}{}", omsi_ui::i18n::english(&text));
    omsi_ui::i18n::said(text, english)
}

pub(crate) fn from_plugin(text: &str) -> String {
    omsi_ui::i18n::said(text.to_string(), format!("{PLUGIN}{text}"))
}

/// The topic of a message of the game's (`App::service_msg`), by its English text.
pub(crate) fn topic(english: &str, kind: NoticeKind) -> Topic {
    if english.starts_with(PASSENGER) {
        return Topic::Passengers;
    }
    if english.starts_with(PLUGIN) {
        return Topic::Plugins;
    }
    match kind {
        NoticeKind::Alert | NoticeKind::Warn => return Topic::Alerts,
        NoticeKind::Action => return Topic::HowTo,
        _ => {}
    }
    let m = english.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| m.contains(w));
    let starts = |words: &[&str]| words.iter().any(|w| m.starts_with(w));
    if starts(&["crash: "]) || has(&["accident", "pedestrian", "police"]) {
        Topic::Accidents
    } else if starts(&["clock: ", "date: ", "time speed", "tomorrow.io"])
        || has(&["weather", "metar"])
    {
        Topic::Weather
    } else if has(&[
        "the host",
        "server",
        "player",
        "lan session",
        "bus sync",
        "administer",
        "conductor",
    ]) {
        Topic::Online
    } else if starts(&["position ", "flashlight", "head ", "vr ", "desktop "])
        || has(&["camera", "mirror", " view"])
    {
        Topic::View
    } else if starts(&[
        "gear ",
        "points ",
        "ibis: ",
        "radio ",
        "the bus radio",
        "no radio",
    ]) || has(&[
        "saloon light",
        "cruise",
        "pantograph",
        "steering",
        "game controller",
        "autopilot",
        "ai drives",
        "passenger compartment",
        "into service",
        "requested at door",
        "charging",
        "charged: ",
        "refuel",
        "washing",
        "washed: ",
        "repaired",
        "the till",
        "pole",
        "gearbox",
    ]) {
        Topic::Controls
    } else {
        Topic::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_topic_has_its_key() {
        assert_eq!(Topic::Server as usize + 1, KEYS.len());
        assert_eq!(at("notes_weather"), Some(Topic::Weather as usize));
        assert_eq!(at("notes_other"), Some(Topic::Other as usize));
        assert_eq!(at("notes"), None);
    }

    #[test]
    fn a_message_goes_to_its_topic() {
        use NoticeKind::{Action, Alert, Info, Success, Warn};
        for (text, kind, want) in [
            ("Weather: Rain", Info, Topic::Weather),
            ("Weather saved: Rain", Success, Topic::Weather),
            ("Clock: 12:30", Info, Topic::Weather),
            ("Driver camera 2 of 4", Info, Topic::View),
            (
                "Mirror 1: +2.0\u{b0} across, +0.0\u{b0} up",
                Info,
                Topic::View,
            ),
            ("Gear 3", Info, Topic::Controls),
            ("Radio 2 plays FFH", Info, Topic::Controls),
            ("Refuelling: 120 l", Info, Topic::Controls),
            ("Crash: 40 kJ", Info, Topic::Accidents),
            ("Pedestrian knocked down!", Info, Topic::Accidents),
            ("The host refuelled your bus", Info, Topic::Online),
            ("The weather could not be saved: x", Alert, Topic::Alerts),
            (
                "In a LAN session the host sets the weather",
                Warn,
                Topic::Alerts,
            ),
            ("Press a key for this action", Action, Topic::HowTo),
            ("Fleet number 2412", Info, Topic::Other),
            (
                "Under 30 fps: lighter graphics for this drive",
                Info,
                Topic::Other,
            ),
        ] {
            assert_eq!(topic(text, kind), want, "{text}");
        }
    }

    #[test]
    fn free_texts_keep_who_said_them() {
        let said = from_passenger("Il fait froid ici".into());
        assert_eq!(said, "Il fait froid ici");
        let english = omsi_ui::i18n::english(&said);
        assert_eq!(topic(&english, NoticeKind::Info), Topic::Passengers);
        let said = from_plugin("Camera weather");
        let english = omsi_ui::i18n::english(&said);
        assert_eq!(topic(&english, NoticeKind::Info), Topic::Plugins);
    }
}
