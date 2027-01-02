use super::*;

#[test]
fn preparation_survives_settings_round_trip_and_old_profiles() {
    let key = "trip_prep_minutes";
    for (input, expected) in [
        ("0", 0),
        ("30", 30),
        ("-1", 0),
        ("31", 30),
        ("bad", 2),
        ("1.5", 2),
    ] {
        let settings = settings_from_text(Some(&format!("{key}={input}\n")));
        assert_eq!(settings[key], expected);
        let saved = settings_to_text(&settings, None);
        assert_eq!(settings_from_text(Some(&saved))[key], expected);
    }
    assert_eq!(settings_from_text(None)[key], 2);
    assert_eq!(settings_from_text(Some("use_real_time=0\n"))[key], 2);
}

#[test]
fn preparation_keeps_the_chosen_clock_and_trip() {
    for minutes in [10, 15, 20, 25, 26, 29, 30] {
        let (start, date, _) = trip_start("2024-03-01", 60., minutes, false, None);
        let d = Duty {
            map: "maps/x/global.cfg".into(),
            bus: "Vehicles/x.bus".into(),
            time: format!("{:02}:{:02}", start / 60, start % 60),
            date: Some(date),
            line: Some("14".into()),
            tour: Some("1".into()),
            trip: Some("5".into()),
            whole_tour: true,
            ..Default::default()
        };
        let a = duty_args_for_root(&d, Path::new("test-omsi")).unwrap();
        assert!(a.windows(2).any(|p| p == ["--date", "2024-02-29"]));
        assert!(
            a.windows(2)
                .any(|p| p == ["--time", &format!("23:{}", 61 - minutes)])
        );
        assert!(a.windows(2).any(|p| p == ["--trip", "5"]));
        assert!(a.iter().any(|arg| arg == "--keep-time"));
    }
}

/// A station the profile marks "none" is left out of the lists (#5540); a depot run, which
/// passes every station, keeps its own.
#[test]
fn stations_driven_by_are_marked_as_passed() {
    let profile = |other_stopping: Vec<(i32, i32)>| omsi_timetable::TripProfile {
        other_stopping,
        ..Default::default()
    };
    let p = profile(vec![(1, 2), (2, 1), (9, 2), (-1, 2)]);
    assert_eq!(
        passed_stations(Some(&p), 4),
        (vec![false, true, false, false], 3)
    );
    let depot_run = profile(vec![(0, 2), (1, 2), (2, 2)]);
    assert_eq!(passed_stations(Some(&depot_run), 3), (vec![false; 3], 0));
    assert_eq!(passed_stations(None, 2), (vec![false; 2], 2));
}
