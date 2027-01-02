use super::*;

/// A quality preset sets the graphics mode with the rest of what it holds and leaves what is not
/// graphics alone; Medium is Vanilla+ as it starts, Ultra is Enhanced with ray tracing.
#[test]
fn quality_presets_set_the_mode_and_keep_the_rest() {
    for start in ["vanilla", "vanilla_plus", "enhanced", "enhanced_plus"] {
        for (_, preset) in graphics_presets() {
            let mut v = settings_from_text(Some(&format!(
                "graphics={start}\ngraphics_api=gl\nlanguage=PTB\nai_unsched_factor=25\n"
            )));
            apply_graphics_profile(&preset, &mut v);
            let saved = settings_from_text(Some(&settings_to_text(&v, None)));
            assert_eq!(saved["graphics_api"], "gl");
            assert_eq!(saved["language"], "PTB");
            assert_eq!(saved["ai_unsched_factor"], 25);
            for (key, x) in preset.as_object().unwrap() {
                assert_eq!(
                    saved[key.as_str()].to_string().trim_matches('"'),
                    x.to_string().trim_matches('"'),
                    "{start}: {key}"
                );
            }
        }
    }
    let modes: Vec<&str> = graphics_presets()
        .iter()
        .map(|(_, p)| effective_mode(p))
        .collect();
    assert_eq!(
        modes,
        [
            "vanilla",
            "vanilla_plus",
            "enhanced",
            "enhanced",
            "enhanced",
            "enhanced_plus"
        ]
    );
    let names: Vec<&str> = graphics_presets().iter().map(|(n, _)| *n).collect();
    assert_eq!(names, ["Low", "Medium", "High", "Extra", "Max", "Ultra"]);
    // Medium is what the game starts with
    let defaults = settings_from_text(None);
    let medium = &graphics_presets()[1].1;
    for (k, x) in medium.as_object().unwrap() {
        assert_eq!(
            defaults[k.as_str()].to_string().trim_matches('"'),
            x.to_string().trim_matches('"'),
            "{k}"
        );
    }
}

/// Each step up is at least as much as the one below it: the lights' shadows, the street light and
/// the ray tracing only ever switch on as the level rises, and Ultra has them all.
#[test]
fn the_presets_rise_in_steps() {
    let rank = |s: &str, order: &[&str]| order.iter().position(|o| *o == s).unwrap();
    let p = graphics_presets();
    for w in p.windows(2) {
        let (a, b) = (&w[0].1, &w[1].1);
        assert!(
            rank(
                b["light_shadows"].as_str().unwrap(),
                &["off", "street", "all"]
            ) >= rank(
                a["light_shadows"].as_str().unwrap(),
                &["off", "street", "all"]
            )
        );
        assert!(b["shadow_size"].as_i64() >= a["shadow_size"].as_i64());
        assert!(b["anisotropy"].as_i64() >= a["anisotropy"].as_i64());
        assert!(b["ray_tracing"].as_bool() >= a["ray_tracing"].as_bool());
    }
    let ultra = &p[5].1;
    assert_eq!(
        (
            &ultra["ray_tracing"],
            &ultra["light_shadows"],
            &ultra["cloud_shadows"],
            &ultra["light_glow"],
            &ultra["puddles"],
            &ultra["street_light"]
        ),
        (
            &json!(true),
            &json!("all"),
            &json!(true),
            &json!(true),
            &json!("high"),
            &json!("on")
        )
    );
    // the volumetric fog is on in every preset (the Vanilla modes draw none), as it is by default
    assert!(
        p.iter()
            .all(|(_, preset)| preset["volumetric_fog"] == json!(true)),
        "{p:?}"
    );
    for (name, preset) in &p {
        assert!(preset.get("video_memory").is_none(), "{name}");
        assert!(preset.get("cloud_quality").is_none(), "{name}");
        assert_eq!(preset["clouds"], true, "{name}");
        assert_eq!(preset["reflections"], 1.0, "{name}");
    }
}

/// Low is Vanilla: it starts with the sun's shadows off, keeps ambient occlusion and detail grain
/// as they are, and leaves what is not graphics (the video memory) alone. The other presets start
/// the shadows on; the player can change them after any preset.
#[test]
fn low_then_back_to_vanilla_plus_sets_then_restores_the_shadows() {
    let low = &graphics_presets()[0].1;
    for k in ["ssao", "detail_textures", "ground_bump"] {
        assert!(low.get(k).is_none(), "{k}");
    }
    assert_eq!(low["shadows"], json!(false));
    let mut v = settings_from_text(Some("graphics=vanilla_plus\nvideo_memory=3000\n"));
    apply_graphics_profile(low, &mut v);
    assert_eq!(effective_mode(&v), "vanilla");
    let saved = settings_from_text(Some(&settings_to_text(&v, None)));
    assert_eq!(saved["shadow_size"], 512);
    assert_eq!(saved["view_distance"], "300");
    assert_eq!(saved["max_obj_dist"], "300");
    assert_eq!(
        (
            &saved["shadows"],
            &saved["ssao"],
            &saved["detail_textures"],
            &saved["ground_bump"],
            &saved["video_memory"]
        ),
        (
            &json!(false),
            &json!(true),
            &json!(true),
            &json!(false),
            &json!(3000)
        )
    );
    let mut back = saved.clone();
    apply_graphics_profile(&graphics_presets()[1].1, &mut back);
    assert_eq!(effective_mode(&back), "vanilla_plus");
    assert_eq!(
        (&back["shadows"], &back["ssao"]),
        (&json!(true), &json!(true))
    );
    // the options that cost most are off in the defaults and in every preset below Extra
    let defaults = settings_from_text(None);
    assert_eq!(
        (
            &defaults["light_glow"],
            &defaults["cloud_shadows"],
            &defaults["light_shadows"],
            &defaults["volumetric_fog"]
        ),
        (&json!(false), &json!(false), &json!("off"), &json!(true))
    );
    let off = settings_from_text(Some("volumetric_fog=0\n"));
    assert_eq!(
        settings_from_text(Some(&settings_to_text(&off, None)))["volumetric_fog"],
        json!(false)
    );
    for (name, p) in &graphics_presets()[..3] {
        assert_eq!(
            (&p["light_glow"], &p["cloud_shadows"]),
            (&json!(false), &json!(false)),
            "{name}"
        );
    }
}

/// A file of the days of Enhanced+ (`graphics=enhanced_plus`) reads as Enhanced with ray tracing
/// on, and is written that way.
#[test]
fn enhanced_plus_is_enhanced_with_ray_tracing() {
    let v = settings_from_text(Some("graphics=enhanced_plus\n"));
    assert_eq!(
        (&v["graphics"], &v["ray_tracing"], &v["enhanced"]),
        (&json!("enhanced"), &json!(true), &json!(true))
    );
    assert_eq!(effective_mode(&v), "enhanced_plus");
    let text = settings_to_text(&v, None);
    assert!(
        text.contains("graphics=enhanced\n") && text.contains("ray_tracing=1\n"),
        "{text}"
    );
    let v = settings_from_text(Some("graphics=enhanced\nray_tracing=0\n"));
    assert_eq!(effective_mode(&v), "enhanced");
    // ray tracing without Enhanced draws nothing traced
    let v = settings_from_text(Some("graphics=vanilla_plus\nray_tracing=1\n"));
    assert_eq!(effective_mode(&v), "vanilla_plus");
}

#[test]
fn a_phone_starts_from_the_games_phone_defaults() {
    let phone = settings_from_text_on(None, true);
    let saved = settings_from_text_on(Some(&settings_to_text(&phone, None)), false);
    for (k, x) in [
        ("msaa", json!(2)),
        ("anisotropy", json!(4)),
        ("ssao", json!(false)),
        ("shadow_size", json!(1024)),
        ("mirror_size", json!(128)),
        ("max_fps", json!(60)),
        ("max_obj_dist", json!("900")),
        ("pax_density", json!(0.7)),
        ("navigator_corner", json!("top-center")),
        ("mirror_refresh", json!("eco")),
        ("detail_textures", json!(false)),
        ("sim_thread", json!(false)),
        ("min_fps", json!(0)),
        ("audio_acoustics", json!(false)),
        ("audio_headphones", json!("off")),
        ("ai_cyclists", json!(false)),
        ("cold_breath", json!(false)),
        ("fallen_leaves", json!(false)),
        ("pigeons", json!(false)),
        ("street_pets", json!(false)),
        ("bird_flocks", json!(false)),
    ] {
        assert_eq!(phone[k], x, "{k}");
        assert_eq!(saved[k], x, "{k}");
    }
    let desktop = settings_from_text_on(None, false);
    assert_eq!(
        (
            &desktop["msaa"],
            &desktop["max_obj_dist"],
            &desktop["navigator_corner"]
        ),
        (&json!(2), &json!("auto"), &json!("bottom-left"))
    );
    let file = settings_from_text_on(Some("msaa=8\nmax_obj_dist=1500\n"), true);
    assert_eq!(
        (&file["msaa"], &file["max_obj_dist"], &file["anisotropy"]),
        (&json!(8), &json!("1500"), &json!(4))
    );
    for (k, d) in desktop.as_object().unwrap() {
        if ![
            "msaa",
            "anisotropy",
            "ssao",
            "shadow_size",
            "mirror_size",
            "max_fps",
            "sim_thread",
            "max_obj_dist",
            "pax_density",
            "navigator_corner",
            "mirror_refresh",
            "detail_textures",
            "min_fps",
            "audio_acoustics",
            "audio_headphones",
            "ai_cyclists",
            "cold_breath",
            "fallen_leaves",
            "pigeons",
            "street_pets",
            "bird_flocks",
        ]
        .contains(&k.as_str())
        {
            assert_eq!(&phone[k.as_str()], d, "{k}");
        }
    }
}

#[test]
fn a_graphics_profile_holds_the_whole_graphics_tab() {
    for k in [
        "shadow_blobs",
        "brightness",
        "night_brightness",
        "nightmap_glow",
        "gpu_texture_compression",
    ] {
        assert!(GRAPHICS_PROFILE_KEYS.contains(&k), "{k}");
    }
    let mut mine = settings_from_text(None);
    for (k, x) in [
        ("shadow_blobs", json!(false)),
        ("brightness", json!(0.7)),
        ("night_brightness", json!(1.5)),
        ("nightmap_glow", json!(2.0)),
        ("gpu_texture_compression", json!(false)),
        ("graphics", json!("enhanced")),
        ("language", json!("PTB")),
    ] {
        mine[k] = x;
    }
    let mut profile = serde_json::Map::new();
    for k in GRAPHICS_PROFILE_KEYS {
        profile.insert(k.to_string(), mine[k].clone());
    }
    let mut other = settings_from_text(None);
    apply_graphics_profile(&Value::Object(profile), &mut other);
    let saved = settings_from_text(Some(&settings_to_text(&other, None)));
    assert_eq!(
        (
            &saved["shadow_blobs"],
            &saved["brightness"],
            &saved["night_brightness"],
            &saved["nightmap_glow"],
            &saved["gpu_texture_compression"],
            &saved["graphics"]
        ),
        (
            &json!(false),
            &json!(0.7),
            &json!(1.5),
            &json!(2.0),
            &json!(false),
            &json!("enhanced")
        )
    );
    assert_eq!(saved["language"], "ENG");
}

/// The wet roads' reflections are saved by the launcher, kept in graphics profiles, and
/// high in a file that has none (as they were).
#[test]
fn puddles_are_saved_and_kept_in_graphics_profiles() {
    assert_eq!(settings_from_text(None)["puddles"], "high");
    for q in ["off", "low", "high"] {
        let v = settings_from_text(Some(&format!("puddles={q}\n")));
        assert_eq!(
            settings_from_text(Some(&settings_to_text(&v, None)))["puddles"],
            q
        );
    }
    assert_eq!(settings_from_text(Some("puddles=ultra"))["puddles"], "high");
    assert!(GRAPHICS_PROFILE_KEYS.contains(&"puddles"));
}

/// The enhanced clouds' quality is saved by the launcher and kept in graphics profiles.
#[test]
fn cloud_quality_is_saved_and_kept_in_graphics_profiles() {
    assert_eq!(settings_from_text(None)["cloud_quality"], "high");
    for q in ["high", "low"] {
        let v = settings_from_text(Some(&format!("graphics=enhanced\ncloud_quality={q}\n")));
        assert_eq!(
            settings_from_text(Some(&settings_to_text(&v, None)))["cloud_quality"],
            q
        );
    }
    assert_eq!(
        settings_from_text(Some("cloud_quality=auto"))["cloud_quality"],
        "high"
    );
    assert!(GRAPHICS_PROFILE_KEYS.contains(&"cloud_quality"));
}

#[test]
fn the_day_before_crosses_months_and_years() {
    assert_eq!(day_before(20261007), 20261006);
    assert_eq!(day_before(20261001), 20260930);
    assert_eq!(day_before(20240301), 20240229);
    assert_eq!(day_before(20260101), 20251231);
}

#[test]
fn deleting_one_driver_keeps_other_and_unowned_runs() {
    let dir = std::env::temp_dir().join(format!("omsi_profile_cleanup_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let write = |file: &str, driver: &str| {
        let session = Session {
            driver: driver.into(),
            ..Default::default()
        };
        std::fs::write(dir.join(file), serde_json::to_vec(&session).unwrap()).unwrap();
    };
    write("mine.json", "Isaac");
    write("mine-case.json", "ISAAC");
    write("other.json", "Isaac S.");
    std::fs::write(dir.join("unknown.json"), "{broken").unwrap();
    std::fs::create_dir_all(dir.join("folder.json")).unwrap();
    delete_profile_sessions(&dir, "isaac").unwrap();
    assert!(!dir.join("mine.json").exists());
    assert!(!dir.join("mine-case.json").exists());
    assert!(dir.join("other.json").exists());
    assert!(dir.join("unknown.json").exists());
    assert!(dir.join("folder.json").is_dir());
    // Repeating deletion, and a profile with no history directory, are harmless.
    delete_profile_sessions(&dir, "Isaac").unwrap();
    delete_profile_sessions(&dir.join("absent"), "Isaac").unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_delete_request_needs_a_plain_profile_name() {
    for name in ["", " ", "../other", "a\\b", "C:other"] {
        assert!(delete_profile(name).is_err());
    }
}

#[test]
fn the_reflections_are_a_strength_and_older_files_read_as_on_or_off() {
    for (text, x) in [
        ("reflections=1\n", 1.0),
        ("reflections=0\n", 0.0),
        ("reflections=true\n", 1.0),
        ("reflections=0.35\n", 0.35),
        ("reflections=7\n", 1.0),
    ] {
        let v = settings_from_text(Some(text));
        assert_eq!(v["reflections"], x, "{text}");
        assert_eq!(
            settings_from_text(Some(&settings_to_text(&v, None)))["reflections"],
            x,
            "{text}"
        );
    }
    let mut v = settings_from_text(None);
    v["reflections"] = json!(false);
    assert_eq!(
        settings_from_text(Some(&settings_to_text(&v, None)))["reflections"],
        0.0
    );
}

/// Expensive transitional lighting and accumulated snow should be opt-in in a new install,
/// without overriding existing player selections or switching on with a quality preset.
#[test]
fn expensive_effects_default_off_and_manual_choices_survive() {
    let defaults = settings_from_text(None);
    assert_eq!(defaults["light_shadows"], "off");
    assert_eq!(defaults["road_snow"], false);
    assert_eq!(graphics_presets()[1].1["light_shadows"], "off");
    for (name, preset) in graphics_presets() {
        assert!(
            preset.get("road_snow").is_none(),
            "{name}: changing presets must not re-enable snow"
        );
    }
    let enabled = settings_from_text(Some(
        "graphics=enhanced\nlight_shadows=street\nroad_snow=1\n",
    ));
    let saved = settings_to_text(&enabled, None);
    let restored = settings_from_text(Some(&saved));
    assert_eq!(restored["light_shadows"], "street");
    assert_eq!(restored["road_snow"], true);
}

#[test]
fn road_and_traffic_brightness_survive_launcher_roundtrip_and_profiles() {
    let mut settings = settings_from_text(Some("road_glare=0.35\ntraffic_headlights=1.6\n"));
    assert_eq!(settings["road_glare"], 0.35);
    assert_eq!(settings["traffic_headlights"], 1.6);
    let saved = settings_to_text(&settings, None);
    let again = settings_from_text(Some(&saved));
    assert_eq!(again["road_glare"], 0.35);
    assert_eq!(again["traffic_headlights"], 1.6);
    let profile = settings.clone();
    settings["road_glare"] = json!(2.0);
    apply_graphics_profile(&profile, &mut settings);
    assert_eq!(settings["road_glare"], 0.35);
    assert_eq!(settings["traffic_headlights"], 1.6);
}

fn graphics_profile_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "openomsi-gfx-profiles-{tag}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Each graphics profile is a file of its own: kept, listed, replaced and removed one by one,
/// and the names that look alike - another capital, a slash - stay apart.
#[test]
fn graphics_profiles_are_a_file_each() {
    let dir = graphics_profile_dir("each");
    let mine = json!({ "graphics": "enhanced", "msaa": 4, "language": "PTB" });
    for name in ["High", "high", "a/b", "a_b"] {
        assert_eq!(save_graphics_profile_in(&dir, name, &mine).unwrap(), name);
    }
    let files = std::fs::read_dir(graphics_profiles_dir(&dir))
        .unwrap()
        .count();
    assert_eq!(files, 4);
    let all = graphics_profiles_in(&dir);
    assert_eq!(
        all.keys().map(String::as_str).collect::<Vec<_>>(),
        ["High", "a/b", "a_b", "high"]
    );
    assert_eq!(all["High"], json!({ "graphics": "enhanced", "msaa": 4 }));
    save_graphics_profile_in(&dir, "High", &json!({ "msaa": 8 })).unwrap();
    assert_eq!(graphics_profiles_in(&dir)["High"], json!({ "msaa": 8 }));
    delete_graphics_profile_in(&dir, "a/b").unwrap();
    delete_graphics_profile_in(&dir, "nobody").unwrap();
    assert_eq!(graphics_profiles_in(&dir).len(), 3);
    assert!(save_graphics_profile_in(&dir, "  ", &mine).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file that cannot be read loses only its own profile, and the next profile kept does not
/// take the others with it (the single file did: it read as none, and was written again with
/// the one new profile).
#[test]
fn a_damaged_graphics_profile_file_costs_only_that_profile() {
    let dir = graphics_profile_dir("damaged");
    save_graphics_profile_in(&dir, "Low", &json!({ "msaa": 1 })).unwrap();
    save_graphics_profile_in(&dir, "Ultra", &json!({ "msaa": 8 })).unwrap();
    std::fs::write(graphics_profile_file(&dir, "Low"), "{ not json").unwrap();
    assert_eq!(
        graphics_profiles_in(&dir).keys().collect::<Vec<_>>(),
        ["Ultra"]
    );
    save_graphics_profile_in(&dir, "Medium", &json!({ "msaa": 4 })).unwrap();
    assert_eq!(
        graphics_profiles_in(&dir).keys().collect::<Vec<_>>(),
        ["Medium", "Ultra"]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The one file of 0.3.44 and before is split into files the first time the profiles are
/// asked for, and put aside; a file that is not readable is left alone.
#[test]
fn the_single_graphics_profiles_file_is_split_into_files() {
    let dir = graphics_profile_dir("migrate");
    std::fs::write(
        old_graphics_profiles_path(&dir),
        serde_json::to_string(
            &json!({ "Cinema": { "msaa": 8, "shadows": true }, "Fast": { "msaa": 1 } }),
        )
        .unwrap(),
    )
    .unwrap();
    let all = graphics_profiles_in(&dir);
    assert_eq!(all["Cinema"], json!({ "msaa": 8, "shadows": true }));
    assert_eq!(all["Fast"], json!({ "msaa": 1 }));
    assert!(!old_graphics_profiles_path(&dir).exists());
    assert!(
        old_graphics_profiles_path(&dir)
            .with_extension("json.migrated")
            .exists()
    );
    save_graphics_profile_in(&dir, "Cinema", &json!({ "msaa": 2 })).unwrap();
    assert_eq!(graphics_profiles_in(&dir)["Cinema"], json!({ "msaa": 2 }));
    let bad = graphics_profile_dir("migrate-bad");
    std::fs::write(old_graphics_profiles_path(&bad), "{ broken").unwrap();
    assert!(graphics_profiles_in(&bad).is_empty());
    assert!(old_graphics_profiles_path(&bad).exists());
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&bad);
}

#[test]
fn a_graphics_profile_copied_under_another_file_name_is_one_profile() {
    let dir = graphics_profile_dir("copied");
    save_graphics_profile_in(&dir, "Shared", &json!({ "msaa": 4 })).unwrap();
    let own = graphics_profile_file(&dir, "Shared");
    let copy = graphics_profiles_dir(&dir).join("from a friend.json");
    std::fs::rename(&own, &copy).unwrap();
    assert_eq!(graphics_profiles_in(&dir)["Shared"], json!({ "msaa": 4 }));
    assert!(own.exists() && !copy.exists());
    save_graphics_profile_in(&dir, "Shared", &json!({ "msaa": 8 })).unwrap();
    assert_eq!(
        std::fs::read_dir(graphics_profiles_dir(&dir))
            .unwrap()
            .count(),
        1
    );
    std::fs::copy(&own, &copy).unwrap();
    assert_eq!(graphics_profiles_in(&dir)["Shared"], json!({ "msaa": 8 }));
    assert!(copy.exists());
    delete_graphics_profile_in(&dir, "Shared").unwrap();
    std::fs::remove_file(&copy).unwrap();
    assert!(graphics_profiles_in(&dir).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_web_launcher_knows_every_profile_key() {
    let schema = include_str!("../../../launcher/ui/js/pages/settings-schema.js");
    let (_, keys) = schema.split_once("GRAPHICS_PROFILE_KEYS = [").unwrap();
    let (keys, _) = keys.split_once("];").unwrap();
    for k in GRAPHICS_PROFILE_KEYS {
        assert!(keys.contains(&format!("'{k}'")), "{k}");
    }
}
