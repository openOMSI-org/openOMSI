use super::*;

const FILE_TEXT: &str = "\
[group_road]
NormalCars
2.0

[set_day_of_week]
7
0

[trafficdensity]
0.000
0.100

[trafficdensity]
12.000
0.500

[set_day_of_week]
8
1

[trafficdensity]
0.000
0.200

[group_passenger]
Standard
1.0

[set_day_of_week]
1
0

[trafficdensity]
8.000
1.500
";

fn parsed() -> ExtendedDensity {
    ExtendedDensity::parse(&CfgFile::from_str(FILE, FILE_TEXT))
}

#[test]
fn days_of_the_week_and_holidays_are_read_per_group() {
    let d = parsed();
    let cars = d
        .road_group("normalcars")
        .expect("the road group, by name in any case");
    assert_eq!(cars.factor, 2.0);
    assert_eq!(cars.curve(7, false), Some(&[(0.0, 0.1), (12.0, 0.5)][..]));
    assert_eq!(cars.curve(8, true), Some(&[(0.0, 0.2)][..]));
    // what the file leaves out keeps OMSI 2's curves
    assert_eq!(cars.curve(7, true), None, "Sunday in school holidays");
    assert_eq!(cars.curve(1, false), None, "Monday");
    assert!(d.road_group("Trucks").is_none());
    let pax = d.passenger.as_ref().expect("the passengers");
    assert_eq!(pax.name, "Standard");
    assert_eq!(pax.curve(1, false), Some(&[(8.0, 1.5)][..]));
}

#[test]
fn the_density_is_the_scale_times_the_days_curve() {
    let cars = parsed().road_group("NormalCars").cloned().unwrap();
    let at = |hour| cars.density(7, false, hour).unwrap();
    assert!((at(6.0) - 2.0 * 0.3).abs() < 1e-5, "between the points");
    assert!((at(20.0) - 2.0 * 0.5).abs() < 1e-5, "after the last point");
    assert_eq!(
        cars.density(2, false, 6.0),
        None,
        "a day the file leaves out"
    );
}

#[test]
fn a_public_holiday_is_day_eight() {
    assert_eq!(day_number(0, false), 1, "Monday");
    assert_eq!(day_number(6, false), 7, "Sunday");
    assert_eq!(day_number(2, true), 8, "a holiday on a Wednesday");
}

#[test]
fn days_outside_one_to_eight_and_points_before_a_group_are_left_out() {
    let d = ExtendedDensity::parse(&CfgFile::from_str(
        FILE,
        "[trafficdensity]\n0\n1\n[group_road]\nA\n1\n[set_day_of_week]\n9\n0\n[trafficdensity]\n0\n1\n",
    ));
    assert_eq!(d.road.len(), 1);
    assert!(d.road[0].days.is_empty());
}
