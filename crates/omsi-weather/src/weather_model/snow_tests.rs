use super::*;
use omsi_sim::daylight::SunPlace;

#[test]
fn the_first_flakes_do_not_turn_the_whole_map_white() {
    let clock = omsi_sim::SimClock::default();
    let mut model = WeatherModel::new(&clock, &SunPlace::default(), &None, &None);
    (model.temp, model.precip, model.snow_depth) = (-2.0, 0.5, 0.0);
    let mut was = 0.0;
    for step in 0..=100 {
        model.snow_cover = step as f32 / 100.0;
        let now = model.weather();
        assert_eq!(now.snow, step >= 30, "{step}");
        assert!(now.snow_cover() - was < 0.05, "{step}");
        was = now.snow_cover();
    }
    assert_eq!(was, 1.0);
    // the roads: black in a light snowfall, white in a heavy one, no jump between
    let mut roads = 0.0;
    for step in 0..=100 {
        model.precip = step as f32 / 200.0;
        let now = model.weather();
        assert!(!now.snow_on_road || now.road_snow_cover() == 1.0, "{step}");
        assert!((now.road_snow_cover() - roads).abs() < 0.06, "{step}");
        roads = now.road_snow_cover();
    }
    assert_eq!(roads, 1.0);
}
