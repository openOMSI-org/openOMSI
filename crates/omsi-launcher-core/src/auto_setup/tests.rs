use super::*;
use crate::settings_from_text;

fn computer(gpu_speed: f64, cpu_speed: f64, kind: &str, vram_mb: u64) -> Computer {
    serde_json::from_value(json!({
        "gpu_kind": kind, "vram_mb": vram_mb, "ram_mb": 16_000, "cores": 8,
        "gpu_speed": gpu_speed, "cpu_speed": cpu_speed, "ray_tracing": true,
        "screen": { "width": 1920, "height": 1080, "refresh": 144.0 },
    }))
    .unwrap()
}

fn wish(look: Look) -> Wishes {
    Wishes {
        look,
        ..Default::default()
    }
}

fn step(preset: &str) -> usize {
    ["Low", "Medium", "High", "Extra", "Max", "Ultra"]
        .iter()
        .position(|p| *p == preset)
        .unwrap()
}

#[test]
fn faster_card_never_gets_less_and_smooth_never_more_than_beautiful() {
    let now = settings_from_text(None);
    let mut last = 0;
    for speed in [0.05, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 25.0] {
        let c = computer(speed, 55_000.0, "discrete", 16_000);
        let of = |look| step(plan_on(&c, &wish(look), &now, false).preset);
        assert!(of(Look::Smooth) <= of(Look::Balanced));
        assert!(of(Look::Balanced) <= of(Look::Beautiful));
        assert!(of(Look::Balanced) >= last);
        last = of(Look::Balanced);
    }
}

fn with_upscalers(found: &[&str]) -> Value {
    let mut now = settings_from_text(None);
    now["temporal_upscalers"] = json!(found);
    now
}

fn set_to(plan: &Plan, key: &str) -> Option<Value> {
    let change = plan.changes.iter().find(|c| c.key == key)?;
    Some(change.to.clone())
}

#[test]
fn upscaling_comes_only_with_a_better_step() {
    let native = with_upscalers(&[]);
    let now = with_upscalers(&["fsr4", "fsr3"]);
    let (mut on, mut traced) = (0, 0);
    for look in [Look::Beautiful, Look::Balanced, Look::Smooth] {
        for n in 0..160 {
            let kind = if n < 80 { "integrated" } else { "discrete" };
            let c = computer(0.1 * 1.08f64.powi(n % 80), 110_000.0, kind, 16_000);
            let without = plan_on(&c, &wish(look), &native, false);
            let with = plan_on(&c, &wish(look), &now, false);
            let Some(upscaler) = set_to(&with, "upscaler") else {
                assert_eq!(with, without);
                continue;
            };
            assert_eq!(upscaler, "fsr3");
            assert!(with.fps.unwrap() >= with.target);
            assert!(step(with.preset) >= step(without.preset));
            if step(without.preset) >= step("High") {
                assert_eq!(with.preset, "Ultra");
                traced += 1;
            }
            on += 1;
        }
    }
    assert!(on > 10 && traced > 0, "{on} {traced}");
}

#[test]
fn an_upscaler_no_longer_needed_goes_and_the_players_own_stays() {
    let fast = computer(9.1, 110_000.0, "integrated", 16_000);
    let slow = computer(1.1, 110_000.0, "integrated", 16_000);
    let plan = |c: &Computer, now: &Value| plan_on(c, &wish(Look::Balanced), now, false);
    let mut now = with_upscalers(&["dlss", "fsr4", "fsr3"]);
    assert_eq!(set_to(&plan(&slow, &now), "upscaler"), Some(json!("fsr3")));
    now["upscaler"] = json!("fsr3");
    assert_eq!(
        set_to(&plan(&fast, &now), "upscaler"),
        Some(json!("default"))
    );
    for own in ["dlss", "fsr4", "fsr1"] {
        now["upscaler"] = json!(own);
        assert_eq!(set_to(&plan(&slow, &now), "upscaler"), None);
        assert_eq!(set_to(&plan(&fast, &now), "upscaler"), None);
    }
    now["upscaler"] = json!("default");
    now["triple_screen"] = json!(true);
    assert_eq!(set_to(&plan(&slow, &now), "upscaler"), None);
}

#[test]
fn an_upscaler_gains_what_was_measured() {
    let of = |c: &Computer, upscaled| c.fps(&RUNGS[5], false, upscaled);
    let gain = |c: &Computer| of(c, true) / of(c, false);
    let integrated = gain(&computer(0.2, 110_000.0, "integrated", 0));
    assert!((1.2..1.4).contains(&integrated), "{integrated}");
    let card = gain(&computer(3.0, 110_000.0, "discrete", 16_000));
    assert!((1.0..1.15).contains(&card), "{card}");
}

#[test]
fn every_change_is_a_known_setting_with_an_allowed_value() {
    let now = with_upscalers(&["fsr3"]);
    use style::{Drive::*, Style::*};
    for (drive, style) in [
        (Keyboard, Relaxed),
        (Mouse, Omsi),
        (Gamepad, Realistic),
        (Wheel, Realistic),
    ] {
        for speed in [0.01, 0.3, 0.59, 3.0, 30.0] {
            let wishes = Wishes {
                look: Look::Balanced,
                drive: Some(drive),
                style: Some(style),
            };
            let c = computer(speed, 20_000.0, "integrated", 16_000);
            let plan = plan_on(&c, &wishes, &now, false);
            let mut to = now.clone();
            for c in &plan.changes {
                assert!(now.get(&c.key).is_some(), "{} is no setting", c.key);
                to[&c.key] = c.to.clone();
            }
            let kept = settings_from_text(Some(&crate::settings_to_text(&to, None)));
            for c in &plan.changes {
                assert!(
                    same(&kept[&c.key], &c.to),
                    "{}: {} kept as {}",
                    c.key,
                    c.to,
                    kept[&c.key]
                );
            }
        }
    }
}

#[test]
fn each_style_sets_its_own_world() {
    use style::Style::*;
    let default = settings_from_text(None);
    let world = [
        "auto_announce",
        "ai_overtake_buses",
        "ai_recklessness",
        "ai_double_parking",
        "ai_queue_styles",
        "passenger_connections",
        "ai_varied_days",
    ];
    let of = |style: style::Style| {
        let set = style.settings();
        world.map(|key| !same(&set[key], &default[key]))
    };
    assert_eq!(of(Relaxed), [true, true, false, false, false, false, true]);
    assert_eq!(of(Omsi), [false; 7]);
    assert_eq!(Omsi.settings()["ai_cyclists"], false);
    assert_eq!(Omsi.settings()["cold_breath"], false);
    assert_eq!(Omsi.settings()["fallen_leaves"], false);
    assert_eq!(Omsi.settings()["pigeons"], false);
    assert_eq!(Omsi.settings()["street_pets"], false);
    assert_eq!(Omsi.settings()["bird_flocks"], false);
    assert_eq!(Realistic.settings()["ai_cyclists"], true);
    assert_eq!(of(Realistic), [false, true, true, true, true, true, true]);
}

#[test]
fn a_setup_without_a_style_leaves_the_world_alone() {
    let mut now = settings_from_text(None);
    now["ai_recklessness"] = json!(35.0);
    now["auto_announce"] = json!(true);
    let c = computer(3.0, 55_000.0, "discrete", 16_000);
    let changes = plan_on(&c, &wish(Look::Balanced), &now, false).changes;
    let style = style::Style::Realistic.settings();
    assert!(changes.iter().all(|c| !style.contains_key(&c.key)));
}

#[test]
fn street_light_and_lamp_shadows_come_with_the_step_the_computer_holds() {
    let now = settings_from_text(None);
    let lit = |speed, key: &str| {
        let c = computer(speed, 55_000.0, "discrete", 16_000);
        let plan = plan_on(&c, &wish(Look::Balanced), &now, false);
        plan.changes.iter().any(|c| c.key == key)
    };
    for key in ["street_light", "light_shadows"] {
        assert!(!lit(0.2, key), "{key}");
        assert!(lit(9.1, key), "{key}");
    }
}

#[test]
fn only_a_new_player_without_a_duty_gets_the_bus_ready() {
    let dir = std::env::temp_dir().join(format!("auto-setup-duty-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(duty_in(&dir, true), json!({ "autostart": true }));
    assert_eq!(duty_in(&dir, false), json!({}));
    for own in [json!({ "autostart": false }), json!({ "bus": "a.bus" })] {
        write(&dir, DUTY, &own).unwrap();
        assert_eq!(duty_in(&dir, true), own);
        assert_eq!(duty_in(&dir, false), own);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn both_launchers_have_a_name_for_every_change() {
    let schema = include_str!("../../../../launcher/ui/js/pages/settings-schema.js");
    let web = include_str!("../../../../launcher/ui/js/pages/optimise.js");
    let apple = include_str!("../../../../launcher/ui/js/pages/settings-native.js");
    use style::{Drive::*, Style::*};
    let mut upscaled = false;
    for drive in [Keyboard, Mouse, Gamepad, Wheel] {
        for speed in [0.01, 0.3, 0.44, 1.5, 3.0, 30.0] {
            let wishes = Wishes {
                look: Look::Beautiful,
                drive: Some(drive),
                style: Some(Realistic),
            };
            let c = computer(speed, 20_000.0, "integrated", 16_000);
            for c in plan_on(
                &c,
                &wishes,
                &json!({ "temporal_upscalers": ["fsr3"] }),
                false,
            )
            .changes
            {
                let key = &c.key;
                upscaled |= key == "upscale_quality";
                for (launcher, own) in [("web", web), ("Apple", apple)] {
                    assert!(
                        schema.contains(&format!("key: '{key}'"))
                            || own.contains(&format!("key === '{key}'")),
                        "{launcher}: {key}"
                    );
                }
            }
        }
    }
    assert!(upscaled);
}

#[test]
fn undo_after_two_setups_gives_the_players_own_settings_back() {
    let dir = std::env::temp_dir().join(format!("auto-setup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let own = settings_from_text(None);
    let mut now = own.clone();
    for (speed, look) in [(0.1, Look::Smooth), (30.0, Look::Beautiful)] {
        let c = computer(speed, 55_000.0, "discrete", 16_000);
        let plan = plan_on(&c, &wish(look), &now, false);
        apply_in(&dir, &wish(look), &plan, &mut now).unwrap();
    }
    assert_ne!(now, own);
    assert!(undo_in(&dir, &mut now));
    assert_eq!(now, own);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn undo_after_a_later_setup_keeps_what_was_changed_by_hand() {
    let dir = std::env::temp_dir().join(format!("auto-setup-hand-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut own = settings_from_text(None);
    let mut now = own.clone();
    let set_up = |now: &mut Value, speed: f64| {
        let c = computer(speed, 55_000.0, "discrete", 16_000);
        let plan = plan_on(&c, &wish(Look::Balanced), now, false);
        apply_in(&dir, &wish(Look::Balanced), &plan, now).unwrap();
    };
    set_up(&mut now, 0.1);
    // the drive after it, then the player's own changes
    write(&dir, "settings-before-optimise.json", &now).unwrap();
    now["rain_quality"] = json!("medium");
    now["cloud_quality"] = json!("low");
    write(&dir, "optimise.json", &json!({ "settings": now })).unwrap();
    for (key, by_hand) in [("msaa", json!(8)), ("view_distance", json!("600"))] {
        assert_ne!(now[key], own[key], "{key} was set by the first setup");
        now[key] = by_hand.clone();
        own[key] = by_hand;
    }
    set_up(&mut now, 30.0);
    assert_ne!(now["msaa"], own["msaa"]);
    assert!(undo_in(&dir, &mut now));
    assert_eq!(now, own);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unmeasured_computer_still_gets_a_plan() {
    let plan = plan_on(
        &Computer::default(),
        &wish(Look::Balanced),
        &settings_from_text(None),
        false,
    );
    assert_eq!(plan.fps, None);
    assert!(step(plan.preset) <= step("Medium"));
}

#[test]
fn measured_computers_get_the_step_they_hold() {
    let now = settings_from_text(None);
    let of = |gpu, kind: &str, vram, look| {
        let plan = plan_on(
            &computer(gpu, 55_000.0, kind, vram),
            &wish(look),
            &now,
            false,
        );
        (plan.preset, plan.fps.unwrap())
    };
    // (the graphics part of a desktop processor, then a Radeon RX 7900 XT)
    let (preset, fps) = of(0.206, "integrated", 0, Look::Balanced);
    assert_eq!(preset, "Low");
    assert!((100..=130).contains(&fps), "{fps}");
    // ray tracing only for who asks for the best picture
    assert_eq!(of(9.1, "discrete", 20_000, Look::Balanced).0, "Max");
    assert_eq!(of(9.1, "discrete", 20_000, Look::Beautiful).0, "Ultra");
}

#[test]
fn slow_drives_bring_a_lighter_picture_and_another_computers_do_not() {
    let now = settings_from_text(None);
    let measured = computer(3.0, 55_000.0, "discrete", 16_000);
    let first = plan_on(&measured, &wish(Look::Balanced), &now, false);
    let mut settings = now.clone();
    for c in first.changes {
        settings[&c.key] = c.to;
    }
    let after = |share: f64| {
        let drive = serde_json::from_value(json!({
            "settings": settings, "width": 1920, "height": 1080, "render_scale": 1.0, "refresh": 144,
            "situations": [{
                "weather": "clear", "night": false, "cab": true, "seconds": 300.0,
                "fps": f64::from(first.fps.unwrap()) * share, "gpu_bound": 1.0,
            }],
        }))
        .unwrap();
        let mut c = measured.clone();
        drives::learn(&mut c, &[drive], false);
        plan_on(&c, &wish(Look::Balanced), &now, false)
    };
    let slower = after(0.5);
    assert!(step(slower.preset) < step(first.preset));
    assert!(slower.fps.unwrap() >= 60);
    assert_eq!(after(0.05).preset, first.preset);
}

#[test]
fn every_setup_stands_on_the_levels_of_the_short_page() {
    for phone in [false, true] {
        let now = crate::settings_from_text_on(None, phone);
        for look in [Look::Beautiful, Look::Balanced, Look::Smooth] {
            for n in 0..80 {
                let c = computer(0.02 * 1.1f64.powi(n), 110_000.0, "discrete", 16_000);
                let plan = plan_on(&c, &wish(look), &now, phone);
                let mut set = now.clone();
                for change in &plan.changes {
                    set[&change.key] = change.to.clone();
                }
                for level in crate::graphics_levels(set["graphics"].as_str().unwrap()) {
                    let at = level.at(&set);
                    assert!(
                        at.is_some(),
                        "{} {n}, phone {phone}: {}",
                        plan.preset,
                        level.id
                    );
                }
            }
        }
    }
}
