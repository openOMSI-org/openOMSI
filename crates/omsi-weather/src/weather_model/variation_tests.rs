use super::*;
use omsi_sim::SimClock;
use omsi_sim::daylight::SunPlace;

#[test]
fn parse_seed_handles_default_fixed_random_and_invalid() {
    assert_eq!(parse_seed(""), Some(0));
    assert_eq!(parse_seed("default"), Some(0));
    assert_eq!(parse_seed("auto"), Some(0));
    assert_eq!(parse_seed("0"), Some(0));
    assert_eq!(parse_seed("42"), Some(42));
    assert_ne!(parse_seed("random"), Some(0));
    assert!(parse_seed("random").is_some());
    assert_eq!(parse_seed("not-a-seed"), None);
    assert_eq!(parse_seed("-5"), None);
}

#[test]
fn weather_seed_reproduces_and_varies_fixed_dates() {
    let clock = SimClock {
        year: 2026,
        day_of_year: 200,
        time: 10.0 * 3600.0,
        ..Default::default()
    };
    let p = SunPlace::default();
    let a1 = WeatherModel::new_with_seed(&clock, &p, &None, &None, 123);
    let a2 = WeatherModel::new_with_seed(&clock, &p, &None, &None, 123);
    let b = WeatherModel::new_with_seed(&clock, &p, &None, &None, 456);
    assert_eq!(a1.temp, a2.temp);
    assert_eq!(a1.deck, a2.deck);
    assert_eq!(a1.cumulus, a2.cumulus);
    let differs = (a1.temp - b.temp).abs() > 0.05
        || (a1.deck - b.deck).abs() > 0.02
        || (a1.cumulus - b.cumulus).abs() > 0.02
        || (a1.rh_up - b.rh_up).abs() > 0.02;
    assert!(differs);
}

#[test]
fn default_seed_keeps_year_seed_formula() {
    for year in [1989_i32, 2024, 2026] {
        let expected = (year.rem_euclid(100_000) as u32).wrapping_mul(2_654_435_761);
        assert_eq!(model_year_seed(year, 0), expected);
        assert_ne!(model_year_seed(year, 1), expected);
    }
}

#[test]
fn elapsed_seconds_crosses_year_boundaries_continuously() {
    let jan1_2025 = SimClock {
        year: 2025,
        day_of_year: 1,
        time: 600.0,
        ..Default::default()
    };
    assert_eq!(elapsed_seconds(2024, (366, 85_800.0), &jan1_2025), 1200.0);
    let dec31_2024 = SimClock {
        year: 2024,
        day_of_year: 366,
        time: 85_800.0,
        ..Default::default()
    };
    assert_eq!(elapsed_seconds(2025, (1, 600.0), &dec31_2024), -1200.0);
    let jan1_2026 = SimClock {
        year: 2026,
        day_of_year: 1,
        time: 300.0,
        ..Default::default()
    };
    assert_eq!(elapsed_seconds(2025, (365, 86_100.0), &jan1_2026), 600.0);
    assert_eq!(elapsed_seconds(2024, (1, 0.0), &jan1_2026), f64::INFINITY);
    assert_eq!(
        elapsed_seconds(i32::MAX, (365, 0.0), &jan1_2026),
        f64::INFINITY
    );
}

#[test]
fn new_year_midnight_steps_smoothly() {
    let p = SunPlace::default();
    let clock = SimClock {
        year: 2024,
        day_of_year: 366,
        time: 23.0 * 3600.0 + 50.0 * 60.0,
        ..Default::default()
    };
    let mut m = WeatherModel::new_with_seed(&clock, &p, &None, &None, 0);
    let start_hours = m.hours;
    let mut last_temp = m.temp;
    let mut last_deck = m.deck;
    let mut last_cu = m.cumulus;
    for _ in 0..6 {
        m.step(2024, &p, 300.0 / 3600.0);
        assert!((m.temp - last_temp).abs() < 0.8);
        assert!((m.deck - last_deck).abs() < 0.1);
        assert!((m.cumulus - last_cu).abs() < 0.1);
        last_temp = m.temp;
        last_deck = m.deck;
        last_cu = m.cumulus;
    }
    assert!((m.hours - (start_hours + 0.5)).abs() < 1e-4);
}

#[test]
fn autumn_mornings_include_both_broken_and_grey_skies() {
    let clock = SimClock {
        year: 2026,
        day_of_year: 270,
        time: 0.0,
        ..Default::default()
    };
    let p = SunPlace::default();
    let mut m = WeatherModel::new(&clock, &p, &None, &None);
    let mut open = 0;
    let mut grey = 0;
    for _ in 0..60 {
        for hour in 0..24 {
            m.step(2026, &p, 1.0);
            if hour == 7 {
                if m.deck < 0.45 {
                    open += 1;
                } else if m.deck > 0.55 {
                    grey += 1;
                }
            }
        }
    }
    assert!(open >= 10, "open autumn mornings {open}");
    assert!(grey >= 5, "grey autumn mornings {grey}");
}

#[test]
fn weather_output_sets_continuous_cloud_cover() {
    let clock = SimClock::default();
    let p = SunPlace::default();
    let mut m = WeatherModel::new(&clock, &p, &None, &None);
    m.cumulus = 0.42;
    m.deck = 0.18;
    assert_eq!(m.weather().cloud_cover, Some(0.42));
    m.deck = 0.77;
    assert_eq!(m.weather().cloud_cover, Some(0.77));
}
