//! Groups of settings' initial values shared by desktop and phone, kept out of `lib.rs`.

use serde_json::{Value, json};

// Voice chat in multiplayer: off until switched on (the microphone is then used with a
// talk key held, or open).
pub(crate) fn voice_defaults(v: &mut Value) {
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
pub(crate) fn passenger_defaults(v: &mut Value) {
    v["passenger_connections"] = json!(false);
    v["passenger_transfer_percent"] = json!(20.0);
    v["passenger_hailing"] = json!(false);
    v["passenger_full_bus_reaction"] = json!(false);
    v["pax_short_rides_stand"] = json!(false);
    // (#4014: the riders' weight on the bus's physics, off by default)
    v["passenger_mass"] = json!(true);
    v["passenger_weight_kg"] = json!(75.0);
    v["passenger_weight_fixed"] = json!(false);
    v["passenger_weight_spread"] = json!(0.0);
}
