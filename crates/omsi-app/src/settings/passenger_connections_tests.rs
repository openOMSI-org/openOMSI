//! Regression tests for the optional single-player passenger connections setting.
use super::Settings;

#[test]
fn default_is_off_for_legacy_desktop_and_mobile() {
    assert!(!Settings::phone().passenger_connections);
    assert!(!Settings::desktop().passenger_connections);
    for src in ["", "version=1\n", "passenger_connections=0\n"] {
        let s = Settings::from_text(src);
        assert!(!s.passenger_connections);
        assert_eq!(s.passenger_transfer_percent, 20.0);
    }
}

#[test]
fn chance_clamps_and_never_implicitly_enables() {
    for (input, expected) in [
        ("0", 0.0),
        ("20", 20.0),
        ("100", 100.0),
        ("999", 100.0),
        ("-10", 0.0),
        ("nan", 20.0),
    ] {
        let s = Settings::from_text(&format!("passenger_transfer_percent={input}\n"));
        assert_eq!(s.passenger_transfer_percent, expected);
        assert!(!s.passenger_connections);
    }
}

#[test]
fn both_settings_writers_preserve_optional_preference_and_chance() {
    let key = "passenger_connections";
    for phone in [false, true] {
        assert_eq!(
            omsi_launcher_lib::settings_from_text_on(None, phone)[key],
            false
        );
        for on in [false, true, false] {
            let mut settings = Settings::default();
            settings.passenger_connections = on;
            settings.passenger_transfer_percent = 100.0;
            let native = settings.to_text();
            let mut launcher = omsi_launcher_lib::settings_from_text_on(Some(&native), phone);
            assert_eq!(launcher[key], on);
            assert_eq!(launcher["passenger_transfer_percent"], 100.0);
            launcher["passenger_transfer_percent"] = serde_json::json!(20.0);
            let text = omsi_launcher_lib::settings_to_text(&launcher, Some(&native));
            let restored = Settings::from_text(&text);
            assert_eq!(restored.passenger_connections, on);
            assert_eq!(restored.passenger_transfer_percent, 20.0);
            assert_eq!(
                text.lines()
                    .filter(|line| line.starts_with(&format!("{key}=")))
                    .count(),
                1
            );
        }
    }
}

#[test]
fn all_passenger_options_remain_independent_across_both_writers() {
    for phone in [false, true] {
        for bits in 0..8 {
            let original = Settings {
                passenger_hailing: bits & 1 != 0,
                passenger_full_bus_reaction: bits & 2 != 0,
                passenger_connections: bits & 4 != 0,
                passenger_transfer_percent: 35.0,
                ..Default::default()
            };
            let native = original.to_text();
            let launcher = omsi_launcher_lib::settings_from_text_on(Some(&native), phone);
            let text = omsi_launcher_lib::settings_to_text(&launcher, Some(&native));
            let restored = Settings::from_text(&text);
            assert_eq!(restored.passenger_hailing, original.passenger_hailing);
            assert_eq!(
                restored.passenger_full_bus_reaction,
                original.passenger_full_bus_reaction
            );
            assert_eq!(
                restored.passenger_connections,
                original.passenger_connections
            );
            assert_eq!(restored.passenger_transfer_percent, 35.0);
            for key in [
                "passenger_hailing",
                "passenger_full_bus_reaction",
                "passenger_connections",
                "passenger_transfer_percent",
            ] {
                assert_eq!(
                    text.lines()
                        .filter(|line| line.starts_with(&format!("{key}=")))
                        .count(),
                    1
                );
            }
        }
    }
}

/// Off unless asked for, and kept by the game's and the launcher's writer alike.
#[test]
fn passenger_hailing_requests_is_off_at_first_and_survives_both_settings_writers() {
    let key = "passenger_hailing_requests";
    assert!(!Settings::from_text("version=1\n").passenger_hailing_requests);
    for phone in [false, true] {
        assert_eq!(
            omsi_launcher_lib::settings_from_text_on(None, phone)[key],
            false
        );
        for on in [true, false] {
            let settings = Settings {
                passenger_hailing_requests: on,
                ..Default::default()
            };
            let native = settings.to_text();
            let launcher = omsi_launcher_lib::settings_from_text_on(Some(&native), phone);
            assert_eq!(launcher[key], on);
            let text = omsi_launcher_lib::settings_to_text(&launcher, Some(&native));
            assert_eq!(Settings::from_text(&text).passenger_hailing_requests, on);
        }
    }
}

#[test]
fn announce_universal_is_off_at_first_and_survives_both_settings_writers() {
    assert!(!Settings::from_text("version=1\n").announce_universal);
    for on in [true, false] {
        let settings = Settings {
            announce_universal: on,
            ..Default::default()
        };
        assert_eq!(settings.announce_policy().universal, on);
        let native = settings.to_text();
        let launcher = omsi_launcher_lib::settings_from_text_on(Some(&native), false);
        assert_eq!(launcher["announce_universal"], on);
        let text = omsi_launcher_lib::settings_to_text(&launcher, Some(&native));
        assert_eq!(Settings::from_text(&text).announce_universal, on);
    }
}

#[test]
fn what_fares_are_paid_with_is_the_ticket_packs_until_set() {
    assert_eq!(Settings::from_text("version=1\n").pax_payment, "pack");
    for word in ["cash", "both", "card", "pack"] {
        let settings = Settings {
            pax_payment: word.into(),
            ..Default::default()
        };
        let native = settings.to_text();
        let launcher = omsi_launcher_lib::settings_from_text_on(Some(&native), false);
        assert_eq!(launcher["pax_payment"], word);
        let text = omsi_launcher_lib::settings_to_text(&launcher, Some(&native));
        assert_eq!(Settings::from_text(&text).pax_payment, word);
    }
    assert_eq!(Settings::from_text("pax_payment=gold").pax_payment, "pack");
}

#[test]
fn ai_greet_flash_is_off_at_first_and_survives_both_settings_writers() {
    assert!(!Settings::from_text("version=1\n").ai_greet_flash);
    for on in [true, false] {
        let settings = Settings {
            ai_greet_flash: on,
            ..Default::default()
        };
        let native = settings.to_text();
        let launcher = omsi_launcher_lib::settings_from_text_on(Some(&native), false);
        assert_eq!(launcher["ai_greet_flash"], on);
        let text = omsi_launcher_lib::settings_to_text(&launcher, Some(&native));
        assert_eq!(Settings::from_text(&text).ai_greet_flash, on);
    }
}

#[test]
fn cash_till_is_off_at_first_and_survives_both_settings_writers() {
    assert!(!Settings::from_text("version=1\n").cash_till);
    for on in [true, false] {
        let settings = Settings {
            cash_till: on,
            ..Default::default()
        };
        let native = settings.to_text();
        let launcher = omsi_launcher_lib::settings_from_text_on(Some(&native), false);
        assert_eq!(launcher["cash_till"], on);
        let text = omsi_launcher_lib::settings_to_text(&launcher, Some(&native));
        assert_eq!(Settings::from_text(&text).cash_till, on);
    }
}

/// Off unless asked for, and kept by the game's and the launcher's writer alike.
#[test]
fn pax_need_sign_is_off_at_first_and_survives_both_settings_writers() {
    let key = "pax_need_sign";
    assert!(!Settings::from_text("version=1\n").pax_need_sign);
    for phone in [false, true] {
        assert_eq!(
            omsi_launcher_lib::settings_from_text_on(None, phone)[key],
            false
        );
        for on in [true, false] {
            let settings = Settings {
                pax_need_sign: on,
                ..Default::default()
            };
            let native = settings.to_text();
            let launcher = omsi_launcher_lib::settings_from_text_on(Some(&native), phone);
            assert_eq!(launcher[key], on);
            let text = omsi_launcher_lib::settings_to_text(&launcher, Some(&native));
            assert_eq!(Settings::from_text(&text).pax_need_sign, on);
        }
    }
}

/// Off unless asked for, and kept by the game's and the launcher's writer alike.
#[test]
fn pax_make_way_is_off_at_first_and_survives_both_settings_writers() {
    let key = "pax_make_way";
    assert!(!Settings::from_text("version=1\n").pax_make_way);
    for phone in [false, true] {
        assert_eq!(
            omsi_launcher_lib::settings_from_text_on(None, phone)[key],
            false
        );
        for on in [true, false] {
            let settings = Settings {
                pax_make_way: on,
                ..Default::default()
            };
            let native = settings.to_text();
            let launcher = omsi_launcher_lib::settings_from_text_on(Some(&native), phone);
            assert_eq!(launcher[key], on);
            let text = omsi_launcher_lib::settings_to_text(&launcher, Some(&native));
            assert_eq!(Settings::from_text(&text).pax_make_way, on);
        }
    }
}

/// Off unless asked for, and kept by the game's and the launcher's writer alike.
#[test]
fn pax_ride_back_is_off_at_first_and_survives_both_settings_writers() {
    let key = "pax_ride_back";
    assert!(!Settings::from_text("version=1\n").pax_ride_back);
    for phone in [false, true] {
        assert_eq!(
            omsi_launcher_lib::settings_from_text_on(None, phone)[key],
            false
        );
        for on in [true, false] {
            let settings = Settings {
                pax_ride_back: on,
                ..Default::default()
            };
            let native = settings.to_text();
            let launcher = omsi_launcher_lib::settings_from_text_on(Some(&native), phone);
            assert_eq!(launcher[key], on);
            let text = omsi_launcher_lib::settings_to_text(&launcher, Some(&native));
            assert_eq!(Settings::from_text(&text).pax_ride_back, on);
        }
    }
}

#[test]
fn pax_ask_early_is_off_at_first_and_survives_both_settings_writers() {
    assert!(!Settings::from_text("version=1\n").pax_ask_early);
    for on in [true, false] {
        let settings = Settings {
            pax_ask_early: on,
            ..Default::default()
        };
        let native = settings.to_text();
        let launcher = omsi_launcher_lib::settings_from_text_on(Some(&native), false);
        assert_eq!(launcher["pax_ask_early"], on);
        let text = omsi_launcher_lib::settings_to_text(&launcher, Some(&native));
        assert_eq!(Settings::from_text(&text).pax_ask_early, on);
    }
}

#[test]
fn cold_breath_is_on_at_first_and_off_survives_a_save() {
    assert!(Settings::default().cold_breath);
    let off = Settings {
        cold_breath: false,
        ..Default::default()
    };
    assert!(!Settings::from_text(&off.to_text()).cold_breath);
}

#[test]
fn fallen_leaves_are_on_at_first_and_off_survives_a_save() {
    assert!(Settings::default().fallen_leaves);
    let off = Settings {
        fallen_leaves: false,
        ..Default::default()
    };
    assert!(!Settings::from_text(&off.to_text()).fallen_leaves);
}

#[test]
fn pigeons_are_on_at_first_and_off_survives_a_save() {
    assert!(Settings::default().pigeons);
    let off = Settings {
        pigeons: false,
        ..Default::default()
    };
    assert!(!Settings::from_text(&off.to_text()).pigeons);
}
