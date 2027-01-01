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

#[test]
fn thin_snow_goes_in_seconds_once_nothing_falls() {
    let clock = omsi_sim::SimClock::default();
    let (mut run, _) = ModelRun::start(&clock, &None, &None);
    let mut at = clock.clone();
    // (`speed`: the game's seconds in one of the player's)
    let mut thaw = |speed: f64, depth: f32| {
        run.snow_shown = 1.0;
        let mut was = 1.0;
        for frame in 1..=10_000 {
            (run.model.temp, run.model.precip, run.model.snow_depth) = (3.0, 0.0, depth);
            (run.model.cumulus, run.model.deck) = (0.0, 0.0);
            at.time += speed / 30.0;
            let now = run.refresh(&at, 1.0 / 30.0).snow_cover();
            assert!((0.0..0.002).contains(&(was - now)), "{frame}: {was} {now}");
            if now == 0.0 {
                return frame as f32 / 30.0;
            }
            was = now;
        }
        f32::INFINITY
    };
    assert!((24.0..26.0).contains(&thaw(1.0, 0.8)));
    assert!((24.0..26.0).contains(&thaw(20.0, 0.8)));
    assert_eq!(thaw(1.0, 5.0), f32::INFINITY);
}

#[test]
fn a_jump_or_a_still_clock_leaves_no_half_faded_snow() {
    use shown_snow::follow;
    assert_eq!(follow(0.6, 0.0, 3600.0, 0.02), 0.0);
    assert_eq!(follow(0.6, 1.0, 3600.0, 0.02), 1.0);
    assert_eq!(follow(0.6, 0.0, 0.0, 5.0), 0.6);
    assert!((follow(0.3, 1.0, 0.02, 1.0) - 0.34).abs() < 1e-6);
}
