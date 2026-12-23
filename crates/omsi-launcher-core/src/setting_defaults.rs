//! Groups of settings' initial values shared by desktop and phone, kept out of `lib.rs`.

use serde_json::{Value, json};

/// The groups below, set together (the order does not matter: no key is in two groups).
pub(crate) fn shared_defaults(v: &mut Value) {
    voice_defaults(v);
    passenger_defaults(v);
    display_defaults(v);
}

/// On/off settings read from the text as plain switches (`1`/`true` on), apart from the long
/// list in `settings_from_text_on`.
pub(crate) fn added_switch(key: &str) -> bool {
    matches!(
        key,
        "ssao_cheap" | "share_my_bus" | "sun_glow" | "bench_log" | "pax_belongings"
    )
}

// Graphics and display switches.
fn display_defaults(v: &mut Value) {
    // Vanilla and Vanilla+: the sun's glow (OMSI 2's *Sun glow*, on in its stock options.cfg)
    v["sun_glow"] = json!(true);
    // the benchmark recording: switched in the game's Display menu
    v["bench_log"] = json!(false);
}

// Voice chat in multiplayer: off until switched on (the microphone is then used with a
// talk key held, or open).
fn voice_defaults(v: &mut Value) {
    v["voice_enabled"] = json!(false);
    v["voice_mode"] = json!("ptt");
    v["voice_mic_gain"] = json!(1.0);
    v["voice_threshold_db"] = json!(-45);
    v["voice_input_device"] = json!("");
    v["voice_volume"] = json!(1.0);
    v["voice_volume_nearby"] = json!(1.0);
    v["voice_volume_radio"] = json!(1.0);
    v["voice_range"] = json!(75);
    v["voice_talker_list"] = json!(true);
    v["voice_all_off"] = json!(false);
    // our bus to the servers we join, unless the player turns it off
    v["share_my_bus"] = json!(true);
}

// Keep independent opt-in defaults shared by desktop and phone settings.
fn passenger_defaults(v: &mut Value) {
    // bags, prams and mobility aids (#4836)
    v["pax_belongings"] = json!(true);
    v["passenger_connections"] = json!(false);
    v["passenger_transfer_percent"] = json!(20.0);
    v["passenger_hailing"] = json!(false);
    v["passenger_hailing_requests"] = json!(false);
    v["pax_need_sign"] = json!(false);
    v["passenger_full_bus_reaction"] = json!(false);
    v["pax_short_rides_stand"] = json!(false);
    // (#4014: the riders' weight on the bus's physics, off by default)
    v["passenger_mass"] = json!(true);
    v["passenger_weight_kg"] = json!(75.0);
    v["passenger_weight_fixed"] = json!(false);
    v["passenger_weight_spread"] = json!(0.0);
}
