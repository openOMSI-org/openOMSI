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
