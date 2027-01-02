use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Drive {
    Keyboard,
    Mouse,
    Gamepad,
    Wheel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    Relaxed,
    Omsi,
    Realistic,
}

fn object(v: Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

pub(super) fn number(settings: &Value, key: &str) -> Option<f64> {
    match settings.get(key)? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

impl Drive {
    pub(super) fn settings(self) -> Map<String, Value> {
        object(match self {
            Drive::Keyboard => json!({
                "mouse_steering": false, "steering_linear": false, "old_steering": false,
                "red_steer_spd": true, "brake_hold": true, "blinker_cancel": true,
            }),
            Drive::Mouse => json!({
                "mouse_steering": true, "mouse_pedals": true, "mouse_smooth": true,
                "mouse_hold": true, "blinker_cancel": true,
            }),
            Drive::Gamepad => json!({
                "mouse_steering": false, "pad_buttons": true, "right_stick_look": true,
                "pad_steer_linear": false, "blinker_cancel": true, "ff_enabled": true,
            }),
            Drive::Wheel => json!({
                "mouse_steering": false, "ff_enabled": true, "steer_look": false,
            }),
        })
    }
}

impl Style {
    pub(super) fn settings(self) -> Map<String, Value> {
        let relaxed = self == Style::Relaxed;
        let omsi = self == Style::Omsi;
        let realistic = self == Style::Realistic;
        object(json!({
            "auto_shift": relaxed,
            "maintenance": if realistic { 3 } else { 0 },
            "full_tank": !realistic,
            "realistic_damage": !relaxed,
            "exact_fare": relaxed,
            "pax_bad_driving": !relaxed,
            "pax_need_sign": realistic,
            "ibis_auto_stop": relaxed,
            "pax_late_tolerance_min": if relaxed { 15.0 } else { 5.0 },
            "nav_dynamic_arrows": relaxed,
            "passenger_mass": true,
            "auto_announce": relaxed,
            "ai_overtake_buses": !omsi,
            "ai_recklessness": if realistic { 20.0 } else { 0.0 },
            "ai_double_parking": if realistic { 20.0 } else { 0.0 },
            "ai_queue_styles": realistic,
            "passenger_connections": realistic,
            "ai_varied_days": !omsi,
            "ai_cyclists": !omsi && !cfg!(any(target_os = "android", target_os = "ios")),
            "cold_breath": !omsi && !cfg!(any(target_os = "android", target_os = "ios")),
            "fallen_leaves": !omsi && !cfg!(any(target_os = "android", target_os = "ios")),
            "pigeons": !omsi && !cfg!(any(target_os = "android", target_os = "ios")),
            "street_pets": !omsi && !cfg!(any(target_os = "android", target_os = "ios")),
            "bird_flocks": !omsi && !cfg!(any(target_os = "android", target_os = "ios")),
        }))
    }
}
