use super::*;
use clap::Parser;

#[test]
fn the_clock_is_set_five_minutes_before_the_trip_on_its_day() {
    let args = Args::parse_from(["openomsi"]);
    let mut app = crate::assemble_app(args, Default::default());
    app.settings.time_sync = false;
    app.clock.set_date(2006, 12, 30);
    app.clock.time = 50_000.0;
    let mut d = Drive {
        line: "12".into(),
        tour: "1".into(),
        trip: 0,
        leaves: 36_000.0,
        date: "2006-12-31".into(),
        bus: String::new(),
        shift: None,
    };
    app.set_clock_for(&d);
    assert_eq!(
        (app.clock.day_month(), app.clock.time),
        ((31, 12), 35_700.0)
    );
    d.leaves = 87_000.0;
    app.set_clock_for(&d);
    assert_eq!(
        (app.clock.year, app.clock.time),
        (2007, 300.0),
        "past midnight"
    );
}
