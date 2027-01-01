//! The notes on the screen: the kind of a card, and what it is about (each topic has its own
//! switch).

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NoticeKind {
    Info,
    Warn,
    Alert,
    /// A new openOMSI version (`update_watch`).
    Update,
    /// Something the driver has to do (release the parking brake, start the engine, give
    /// the change): in the accent.
    Action,
    /// Something done (the trip's end, a setting saved).
    Success,
}

impl NoticeKind {
    /// The kind's colour (the launcher's: neutral for information, the accent for what to
    /// do, red for an alert, green for done, blue for an update) and its Material icon.
    pub fn look(self) -> ([u8; 3], &'static str) {
        match self {
            NoticeKind::Info => ([142, 142, 147], "info"),
            NoticeKind::Warn => ([235, 170, 60], "warning"),
            NoticeKind::Alert => ([255, 69, 58], "error"),
            NoticeKind::Update => ([47, 124, 246], "system_update"),
            NoticeKind::Action => ([235, 170, 60], "touch_app"),
            NoticeKind::Success => ([47, 168, 79], "check_circle"),
        }
    }

    /// How long a card of this kind stays when the game shows it on its own (seconds): what
    /// to do and an alert a little longer, to be read while driving.
    pub fn secs(self) -> f32 {
        match self {
            NoticeKind::Action => 7.0,
            NoticeKind::Alert => 8.0,
            NoticeKind::Warn => 6.0,
            _ => 5.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Topic {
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
pub const KEYS: [&str; 11] = [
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

pub fn at(key: &str) -> Option<usize> {
    KEYS.iter().position(|k| *k == key)
}

const PASSENGER: &str = "passenger: ";
const PLUGIN: &str = "plugin: ";

/// Texts of any wording, told apart by what [`omsi_ui::i18n::english`] gives for them.
pub fn from_passenger(text: String) -> String {
    let english = format!("{PASSENGER}{}", omsi_ui::i18n::english(&text));
    omsi_ui::i18n::said(text, english)
}

pub fn from_plugin(text: &str) -> String {
    omsi_ui::i18n::said(text.to_string(), format!("{PLUGIN}{text}"))
}

/// The kind of card a message of the game's is (`App::service_msg`): what went wrong is an
/// alert, a key to press is to do, a slow driver a warning, a change made is done, the
/// rest information.
pub fn message_kind(msg: &str) -> NoticeKind {
    let m = msg.to_ascii_lowercase();
    if [
        "could not",
        "was not",
        "were not",
        "not saved",
        "no duty",
        "failed",
        "error",
        "cannot",
        "too much memory",
    ]
    .iter()
    .any(|w| m.contains(w))
    {
        NoticeKind::Alert
    } else if ["slow", "only the host", "the host sets", "not installed"]
        .iter()
        .any(|w| m.contains(w))
    {
        NoticeKind::Warn
    } else if m.contains(". press ")
        || ["press ", "on foot", "placing: ", "move the mouse"]
            .iter()
            .any(|w| m.starts_with(w))
    {
        NoticeKind::Action
    } else if m.contains("saved") || m.contains("applied") || m.contains("reloaded") {
        NoticeKind::Success
    } else {
        NoticeKind::Info
    }
}

/// The topic of a message of the game's (`App::service_msg`), by its English text.
pub fn topic(english: &str, kind: NoticeKind) -> Topic {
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
    fn a_message_is_told_by_what_it_says() {
        use NoticeKind::*;
        assert_eq!(message_kind("Key binding was not saved: disk full"), Alert);
        assert_eq!(message_kind("No duty: no such tour"), Alert);
        assert_eq!(
            message_kind("The game is using too much memory. Save and start it again soon."),
            Alert
        );
        assert_eq!(
            message_kind("Graphics driver is slow (40 MB/s): the game will stutter."),
            Warn
        );
        assert_eq!(
            message_kind("Press a key for this action (Delete clears it, Esc cancels)"),
            Action
        );
        assert_eq!(
            message_kind("Controller configuration saved and applied"),
            Success
        );
        assert_eq!(message_kind("Fleet number 2412"), Info);
    }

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
