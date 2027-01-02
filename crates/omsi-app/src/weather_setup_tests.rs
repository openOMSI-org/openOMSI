use super::*;

#[test]
fn tomorrow_starts_with_fallback_without_a_natural_model() {
    let args = Args::try_parse_from(["openomsi", "--weather", "tomorrow"]).unwrap();
    let (weather, model) = load_weather_run(&args);
    assert!(
        model.is_none(),
        "natural weather must not overwrite observations"
    );
    assert_eq!(weather.name, "Custom weather");
    assert!(!weather.snow);
    assert!(weather.temp.0.is_finite());
}

#[test]
fn the_weather_drifts_the_classic_clouds_over_the_renderers_tiling() {
    assert_eq!(
        omsi_weather::conditions::CLOUD_PERIOD,
        omsi_render::VANILLA_CLOUD_PERIOD
    );
}

#[test]
fn the_classic_clouds_drift_downwind_by_omsis_angle() {
    let w = omsi_content::weather::Weather {
        wind: (100.0, 5.0),
        ..Default::default()
    };
    let d = cloud_drift_at(&w, 10.0);
    // 100 degrees taken as 100 x pi/200: due east, 50 m in 10 s
    assert!((d[2] - 50.0).abs() < 1e-3 && d[3].abs() < 1e-3, "{d:?}");
}

/// An older `custom:` text kept the index of a cloud type in `c=` as a whole number,
/// where the cover is written with three decimals: `c=1` reads back as Cumulus 1's cover,
/// not as the 1.0 of a closed deck.
#[test]
fn an_old_custom_texts_cloud_index_reads_back_as_its_kinds_cover() {
    for (index, cover) in [0.0, 0.35, 0.55, 0.75, 1.0].into_iter().enumerate() {
        let text = format!("custom:vis=20000;br=1.00;c={index}");
        let c = CustomWeather::parse(&text).expect(&text);
        assert!(
            (c.cloud_cover - cover).abs() < 1e-6,
            "{text}: {} not {cover}",
            c.cloud_cover
        );
    }
    for (text, cover) in [
        ("custom:vis=20000;c=0.000", 0.0),
        ("custom:vis=20000;c=0.550", 0.55),
        ("custom:vis=20000;c=1.000", 1.0),
    ] {
        let c = CustomWeather::parse(text).expect(text);
        assert!(
            (c.cloud_cover - cover).abs() < 1e-6,
            "{text}: {}",
            c.cloud_cover
        );
    }
}

/// What `encode` writes parses back to the same cover, and the weather it makes names a
/// kind with clouds for any cover above none.
#[test]
fn a_custom_weathers_cover_survives_its_own_text() {
    let c = CustomWeather {
        cloud_cover: 0.12,
        ..CustomWeather::default()
    };
    let back = CustomWeather::parse(&c.encode()).expect("its own text");
    assert!(
        (back.cloud_cover - 0.12).abs() < 1e-6,
        "{}",
        back.cloud_cover
    );
    let w = back.to_weather();
    assert_eq!(w.clouds.0, "Cumulus 1");
    assert!((cover_of(&w) - 0.12).abs() < 1e-6);
    assert_eq!(cover_of(&CustomWeather::default().to_weather()), 0.0);
}

#[test]
fn the_cloud_kinds_are_found_by_every_name() {
    assert_eq!(cloud_kind_index("Overcast 1"), Some(4));
    assert_eq!(cloud_kind_index("overcast"), Some(4));
    assert_eq!(cloud_kind_index("Broken"), Some(3));
    assert_eq!(cloud_kind_index("-1"), Some(0));
    assert_eq!(cloud_kind_index("Cirrus 7"), None);
    assert_eq!(cloud_kind_nearest(0.01), 1);
    assert_eq!(cloud_kind_nearest(0.0), 0);
    assert_eq!(cloud_kind_nearest(0.9), 4);
}

/// A cache write that fails mid-way (here: the rename, after the temp file was built and
/// flushed) must not replace the cache already there: the original content stays and the
/// temp file is cleaned up.
#[test]
fn a_failed_midway_cache_write_keeps_the_existing_cache() {
    let pid = std::process::id();
    let dir = std::env::temp_dir().join(format!("openomsi_cache_test_{}_{}", pid, "midway"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // the existing cache: a directory here stands in for a cache already in place - the
    // rename onto it fails (target is not a regular file), so the write cannot finish
    let cp = dir.join("openomsi_climate_cache.cfg");
    std::fs::create_dir_all(&cp).unwrap();
    let sentinel = cp.join("keep-me");
    std::fs::write(&sentinel, "existing cache").unwrap();
    let tmp = cp.with_extension(format!("cfg.{pid}.tmp"));

    let cache = [0.5f32; 366];
    let err = write_climate_cache(&cp, &cache, 1_234_567, 52.5, 13.4);

    assert!(err.is_err(), "the rename must fail");
    assert!(sentinel.exists(), "the existing cache must not be replaced");
    assert_eq!(
        std::fs::read_to_string(&sentinel).unwrap(),
        "existing cache"
    );
    assert!(!tmp.exists(), "the temp file must be cleaned up");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn model_overcast_keeps_broken_skies_blue_and_closed_decks_grey() {
    assert_eq!(model_overcast(0.0), 0.0);
    assert_eq!(model_overcast(0.15), 0.0);
    assert!(model_overcast(0.5) < 0.3);
    assert!((model_overcast(0.85) - 0.85).abs() < 1e-6);
    assert!((model_overcast(0.99) - 0.99).abs() < 1e-6);
}

#[test]
fn weather_seed_flag_is_parsed_without_changing_default() {
    let default_args = Args::try_parse_from(["openomsi"]).unwrap();
    assert_eq!(default_args.weather_seed, None);
    let seeded = Args::try_parse_from(["openomsi", "--weather-seed", "42"]).unwrap();
    assert_eq!(seeded.weather_seed.as_deref(), Some("42"));
    let random = Args::try_parse_from(["openomsi", "--weather-seed", "random"]).unwrap();
    assert_eq!(random.weather_seed.as_deref(), Some("random"));
}

#[test]
fn only_a_known_dry_weather_starts_dry() {
    let of = |w: &str| starts_dry(&Args::try_parse_from(["openomsi", "--weather", w]).unwrap());
    for unknown in ["tomorrow", "cycle", "metar:EDDB", "METAR:EDDB"] {
        assert!(!of(unknown), "{unknown}");
    }
    let clear = omsi_content::weather::Weather::default();
    assert!(is_dry(&clear, 0.0));
    assert!(!is_dry(&clear, 0.1));
    let with = |change: fn(&mut omsi_content::weather::Weather)| {
        let mut w = clear.clone();
        change(&mut w);
        is_dry(&w, 0.0)
    };
    assert!(!with(|w| w.precip = vec![1.0, 80.0]));
    assert!(!with(|w| w.precip = vec![2.0, 80.0]));
    assert!(!with(|w| w.ground_wet[0] = 100.0));
    assert!(!with(|w| w.snow = true));
    assert!(!with(|w| w.snow_lying = Some((0.3, 0.0))));
}
