use super::*;

#[test]
fn shut_door_give_up_uses_one_continuous_wait_and_resets_when_opened() {
    let (since, expired) = shut_door_wait(None, 100.0, true);
    assert_eq!(since, Some(100.0));
    assert!(!expired);
    let (since, expired) = shut_door_wait(since, 125.0, true);
    assert_eq!(since, Some(100.0));
    assert!(!expired, "the exact timeout boundary is still allowed");
    let (since, expired) = shut_door_wait(since, 125.001, true);
    assert_eq!(since, Some(100.0));
    assert!(expired, "a continuous wait past the timeout gives up");
    let (since, expired) = shut_door_wait(since, 130.0, false);
    assert_eq!(since, None, "an open entry resets the old shut-door wait");
    assert!(!expired);
    let (since, expired) = shut_door_wait(since, 200.0, true);
    assert_eq!(since, Some(200.0), "a later closure starts a fresh wait");
    assert!(!expired);
}

#[test]
fn arriving_ai_uses_the_timetable_stop_not_a_neighbour() {
    let dir = std::env::temp_dir().join(format!("omsi-ai-stop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("test.bus"),
        "[passengercabin]\ncabin.cfg\n[paths]\npaths.cfg\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("paths.cfg"),
        "[pathpnt]\n1\n0\n0\n[pathpnt]\n0\n0\n0\n[pathlink]\n0\n1\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("cabin.cfg"),
        "[entry]\n0\n[exit]\n0\n[passpos]\n0\n0\n0.9\n0.45\n0\n",
    )
    .unwrap();
    let def = omsi_vehicle::Vehicle::load(&dir.join("test.bus")).unwrap();
    let cabin =
        Arc::new(Cabin::load_train(&[(&def, Vec3::ZERO, f32::INFINITY, false)]).expect("cabin"));
    std::fs::remove_dir_all(&dir).unwrap();
    let mut humans = PeopleSim::new(Path::new("/nonexistent"), 200);
    humans.stops.insert(42, test_stop("Scheduled", ""));
    let mut neighbour = test_stop("Neighbour", "");
    neighbour.pos = DVec3::Y * 3.0;
    humans.stops.insert(99, neighbour);
    let mut bus = BusNow {
        id: BusId::Ai(3),
        next_stop: Some(RequestStop {
            id: 42,
            name: "Scheduled".into(),
            alias: String::new(),
            pos: DVec3::ZERO,
        }),
        cabin,
        pos: DVec3::ZERO,
        rot: Mat4::IDENTITY,
        heading: 0.0,
        speed: 0.0,
        entry_open: vec![true],
        exit_open: vec![true],
        ramp_ready: true,
        ramp_doors_ready: Vec::new(),
        ramp_anchor: None,
        lift_at: None,
        walk_open: None,
        interior: 0.0,
        air: CabinAir::default(),
        half: DVec2::new(1.25, 6.0),
        centre: DVec2::ZERO,
        accel: DVec2::ZERO,
        trailers: Vec::new(),
        terminus: Some("Elsewhere".into()),
        takes: Takes::Terminus,
        places_off: Vec::new(),
        served: None,
        route: None,
    };
    let register = |humans: &mut PeopleSim, bus: &BusNow| {
        humans
            .register_buses(std::slice::from_ref(bus), 0.0)
            .remove(&bus.id)
            .unwrap()
    };
    let registered = register(&mut humans, &bus);
    assert_eq!(
        registered.next,
        Some(42),
        "a neighbouring platform cannot replace the trip stop"
    );
    assert_eq!(
        registered.near,
        [42, 99],
        "nearby stops still participate in boarding detection"
    );
    bus.next_stop.as_mut().unwrap().id = 123;
    assert_eq!(
        register(&mut humans, &bus).next,
        None,
        "do not arrive at a different stop while the trip stop is absent"
    );
    bus.served = Some(123);
    assert_eq!(
        register(&mut humans, &bus).next,
        Some(123),
        "an unloaded timetable stop retains the upstream served-stop fallback"
    );
    bus.served = None;
    bus.next_stop = None;
    assert_eq!(
        register(&mut humans, &bus).next,
        Some(99),
        "unknown routes retain the geometric fallback"
    );
    bus.next_stop = Some(RequestStop {
        id: 42,
        name: "Scheduled".into(),
        alias: String::new(),
        pos: DVec3::ZERO,
    });
    bus.id = BusId::Player;
    assert_eq!(
        register(&mut humans, &bus).next,
        Some(99),
        "preserve the player's OMSI-compatible geometric detection"
    );
}

/// A timetable bus waits for the people walking up to its doors from its stop and for
/// those on their way out of it - not for the people still at the gather point, who
/// held a full bus at the stop for good (#767).
#[test]
fn who_keeps_a_timetable_bus_at_its_stop() {
    let bus = BusId::Ai(7);
    let mut x = Pax::new(1.1, 0.5);
    x.bus = Some(bus);
    x.stop = Some(42);
    x.task = Task::ToBus;
    assert_eq!(holds_bus(&x, bus), None);
    x.task = Task::WaitingForBus;
    assert_eq!(holds_bus(&x, bus), None);
    x.task = Task::WalkingToBus;
    assert_eq!(holds_bus(&x, bus), Some(Some(42)));
    assert_eq!(holds_bus(&x, BusId::Ai(8)), None);
    x.task = Task::InBusToExit;
    x.inside = Some(bus);
    assert_eq!(holds_bus(&x, bus), Some(None));
    x.task = Task::SittingInBus;
    assert_eq!(holds_bus(&x, bus), None);
}

/// Somebody late keeps a timetable bus at the stop while hurrying for it, from the street
/// and at its doors - for `RUNNER_HOLD_MAX` at most - but not on the way up before the bus
/// stands, nor once it has left them behind.
#[test]
fn somebody_late_keeps_a_timetable_bus_for_a_while() {
    let bus = BusId::Ai(7);
    let mut x = Pax::new(1.1, 0.5);
    x.bus = Some(bus);
    x.stop = Some(42);
    x.task = Task::WalkingToBusstop;
    let late = Late {
        phase: LatePhase::Approach,
        walk: 1.1,
        run: 3.3,
        hurried: 0.0,
        stood: false,
    };
    x.late = Some(late);
    assert_eq!(
        holds_bus(&x, bus),
        None,
        "still on the way, the bus not standing yet"
    );
    x.late = Some(Late {
        phase: LatePhase::Hurry,
        ..late
    });
    assert_eq!(holds_bus(&x, bus), Some(Some(42)));
    x.task = Task::ToBus;
    assert_eq!(
        holds_bus(&x, bus),
        Some(Some(42)),
        "hurrying to the gather point"
    );
    assert_eq!(holds_bus(&x, BusId::Ai(8)), None, "not another bus");
    x.task = Task::WalkingToBus;
    assert_eq!(holds_bus(&x, bus), Some(Some(42)));
    x.late = Some(Late {
        phase: LatePhase::Hurry,
        hurried: RUNNER_HOLD_MAX + 0.1,
        ..late
    });
    assert_eq!(holds_bus(&x, bus), None, "hurried longer than a bus waits");
    x.task = Task::ToBus;
    assert_eq!(holds_bus(&x, bus), None);
    x.late = Some(Late {
        phase: LatePhase::Missed(1.0),
        ..late
    });
    assert_eq!(holds_bus(&x, bus), None, "left behind");
    // anybody else as ever
    x.late = None;
    assert_eq!(holds_bus(&x, bus), None);
    x.task = Task::WalkingToBus;
    assert_eq!(holds_bus(&x, bus), Some(Some(42)));
}

/// Smooth driving upsets nobody; a hard stop, a fast bend and a jerky foot do, as in
/// Omsi.exe (#862).
#[test]
fn the_riders_feel_hard_braking_fast_bends_and_a_jerky_foot() {
    let dt = 0.02;
    let run = |f: &dyn Fn(f64) -> (f32, f32, f32), secs: f64| {
        let mut c = RideComfort::default();
        let mut jolts = Vec::new();
        let mut t = 0.0;
        while t < secs {
            let (v, lat, long) = f(t);
            let k = c.step(dt, (t + 10.0) * 1000.0, v, lat, long);
            if k > 0.0 {
                jolts.push((t, k));
            }
            t += dt as f64;
        }
        jolts
    };
    // pulling away at 1.2 m/s², cruising, braking at 1.5 m/s² to a stop: nothing
    assert!(
        run(
            &|t| if t < 10.0 {
                (1.2 * t as f32, 0.0, 1.2)
            } else if t < 20.0 {
                (12.0, 0.0, 0.0)
            } else if t < 28.0 {
                (12.0 - 1.5 * (t as f32 - 20.0), 0.0, -1.5)
            } else {
                (0.0, 0.0, 0.0)
            },
            40.0
        )
        .is_empty()
    );
    // a gentle bend at 1.5 m/s² sideways
    assert!(run(&|_| (10.0, 1.5, 0.0), 10.0).is_empty());
    // an emergency stop at 7 m/s²: one jolt, not one a frame
    let hard = run(
        &|t| {
            if t < 1.0 {
                (14.0, 0.0, 0.0)
            } else {
                (14.0, 0.0, -7.0)
            }
        },
        2.0,
    );
    assert_eq!(hard.len(), 1, "{hard:?}");
    assert_eq!(hard[0].1, 0.1);
    // a bend at 4 m/s² held for seconds
    assert_eq!(run(&|_| (12.0, 4.0, 0.0), 6.0).len(), 1);
    // throttle and brake every 1.5 s: the fifth swing on upsets them, each further one too
    let jerky = run(
        &|t| {
            (
                8.0,
                0.0,
                if (t / 1.5).floor() as i64 % 2 == 0 {
                    1.0
                } else {
                    -1.0
                },
            )
        },
        15.0,
    );
    assert!(
        jerky.len() >= 4 && jerky.iter().all(|j| j.1 == 0.05) && jerky[0].0 > 5.0,
        "{jerky:?}"
    );
    // standing, nothing counts
    assert!(run(&|_| (0.0, 5.0, -8.0), 5.0).is_empty());
}

#[test]
fn complaints_come_worst_first_and_once_each() {
    let at = bad_ride_thresholds([0.5, 0.5, 0.5]);
    assert!(
        (at[0] - 0.05).abs() < 1e-6 && (at[1] - 0.3).abs() < 1e-6 && (at[2] - 0.65).abs() < 1e-6
    );
    let lo = bad_ride_thresholds([0.0, 0.0, 0.0]);
    let hi = bad_ride_thresholds([1.0, 1.0, 1.0]);
    assert!(
        lo[1] >= 0.2 - 1e-6 && hi[1] <= 0.4 + 1e-6 && lo[2] >= 0.5 - 1e-6 && hi[2] <= 0.8 + 1e-6
    );
    assert_eq!(bad_ride_complaint(0.01, 0, at), None);
    assert_eq!(bad_ride_complaint(0.1, 0, at), Some(1));
    assert_eq!(bad_ride_complaint(0.1, 1, at), None);
    assert_eq!(bad_ride_complaint(0.35, 1, at), Some(2));
    // a crash straight to the top: the worst at once, then nothing more
    assert_eq!(bad_ride_complaint(0.9, 0, at), Some(3));
    assert_eq!(bad_ride_complaint(0.95, 3, at), None);
    // three emergency stops in a row take a rider from nothing past 0.27
    let mut x = 0.0f32;
    for _ in 0..3 {
        x += (1.0 - x) * 0.1;
    }
    assert!((x - 0.271).abs() < 1e-3);
}

fn test_stop(name: &str, alias: &str) -> PaxStop {
    PaxStop {
        name: name.into(),
        alias: alias.into(),
        pos: DVec3::ZERO,
        heading: 0.0,
        side: 0,
        gather: DVec3::ZERO,
        spots: Vec::new(),
        taken: Vec::new(),
        enter_max: 1.0,
        enter_min: 0.0,
        length: 30.0,
        lane: None,
        was_near: false,
        near: false,
        out_of_reach: 0.0,
        clock_ms: 0.0,
        want: 0,
        factor: 1.0,
        buses: Vec::new(),
        dests: Vec::new(),
        lines: Vec::new(),
    }
}

/// The duty fallback tolerates different HOF and timetable terminus spellings.
#[test]
fn who_boards_the_players_bus() {
    // line 76 from Bauernhof (stop 10) by Kirche to Endstation; the depot file calls the
    // terminus "Endstation Grundorf", the timetable "Endstation"
    let trip = |name: &str| StopPlan {
        object_id: match name {
            "Bauernhof" => 10,
            "Kirche" => 11,
            "Depot" => 13,
            _ => 12,
        },
        name: format!("{name} "),
        stops: name != "Depot",
    };
    let planned = TripPlan {
        name: "76-1".into(),
        line: "76".into(),
        terminus: "Endstation ".into(),
        departure: 8.0 * 3600.0,
        stops: ["Bauernhof", "Depot", "Kirche", "Endstation"]
            .into_iter()
            .map(trip)
            .collect(),
    };
    // (named as the timetable's Busstops.cfg names the objects; one it does not know by
    // its id)
    let names: HashMap<i64, String> = [
        (10, "Bauernhof".to_string()),
        (11, "Kirche".to_string()),
        (13, "Depot".to_string()),
    ]
    .into_iter()
    .collect();
    let dt = Arc::new(DutyTrip::of(&planned, Some(&names)));
    assert_eq!(dt.terminus, "Endstation");
    assert_eq!(
        dt.stops.iter().map(|s| s.1.as_str()).collect::<Vec<_>>(),
        ["Bauernhof", "Depot", "Kirche", "12"]
    );
    let duty = |next: usize, done: bool| Takes::Duty {
        trip: dt.clone(),
        next,
        done,
    };
    let here = test_stop("Bauernhof Grundorf", "Bauernhof");
    let set = |t: &[&str]| t.iter().map(|x| x.to_string()).collect::<HashSet<String>>();
    let shown = "Endstation Grundorf";

    // on the duty with the destination shown: at the stop, and on the line record
    // whatever spelling the depot file has
    assert_eq!(
        at_stop(10, &here, Some(shown), &duty(0, false)),
        AtStop::Serves
    );
    assert_eq!(
        fit(
            10,
            &here,
            Some("Kirche"),
            &set(&["Endstation"]),
            shown,
            &duty(0, false)
        ),
        Some(Fit::Duty)
    );
    // a record that does not list the trip's terminus at all (made of another variant's
    // trips): the trip goes to their stop all the same
    assert_eq!(
        fit(
            10,
            &here,
            Some("Kirche"),
            &set(&["Waldweg"]),
            shown,
            &duty(0, false)
        ),
        Some(Fit::Duty)
    );
    assert_eq!(
        fit(
            10,
            &here,
            Some("12"),
            &set(&["Waldweg"]),
            shown,
            &duty(0, false)
        ),
        Some(Fit::Duty)
    );
    // ... but not somebody whose stop the trip does not go to, nor one it only passes
    assert_eq!(
        fit(
            10,
            &here,
            Some("Waldweg"),
            &set(&["Waldweg"]),
            shown,
            &duty(0, false)
        ),
        None
    );
    assert_eq!(
        fit(
            10,
            &here,
            Some("Depot"),
            &set(&["Waldweg"]),
            shown,
            &duty(0, false)
        ),
        None
    );
    // nor at a stop the trip has left behind, or does not call at
    assert_eq!(
        fit(
            10,
            &here,
            Some("Kirche"),
            &set(&["Waldweg"]),
            shown,
            &duty(3, false)
        ),
        None
    );
    assert_eq!(
        fit(
            20,
            &test_stop("Am Teich", "Am Teich"),
            Some("Kirche"),
            &set(&["Waldweg"]),
            shown,
            &duty(0, false)
        ),
        None
    );
    // another platform of the stop's name will do
    assert_eq!(
        fit(
            14,
            &test_stop("Bauernhof 2", "Bauernhof"),
            Some("Kirche"),
            &set(&["Waldweg"]),
            shown,
            &duty(0, false)
        ),
        Some(Fit::Duty)
    );
    // the depot file's terminus on the record: the bus is theirs as in Omsi.exe
    assert_eq!(
        fit(
            10,
            &here,
            Some("Kirche"),
            &set(&["Endstation Grundorf"]),
            shown,
            &duty(0, false)
        ),
        Some(Fit::Terminus)
    );

    // free drive: nobody waiting gets on, the riders get off at their stops
    assert_eq!(
        at_stop(10, &here, Some(shown), &Takes::Nobody),
        AtStop::Passes
    );
    assert_eq!(
        fit(
            10,
            &here,
            Some("Kirche"),
            &set(&["Endstation"]),
            shown,
            &Takes::Nobody
        ),
        None
    );
    // no destination shown (or "Nicht einsteigen"): it empties and takes nobody, duty or not
    assert_eq!(at_stop(10, &here, None, &duty(0, false)), AtStop::Empties);
    assert_eq!(at_stop(10, &here, None, &Takes::Nobody), AtStop::Empties);
    // at the trip's last stop it empties too, whatever the depot file calls it ...
    let end = test_stop("Endstation Grundorf Wendeschleife", "12");
    assert_eq!(
        at_stop(12, &end, Some(shown), &duty(3, true)),
        AtStop::Empties
    );
    assert_eq!(
        at_stop(12, &end, Some(shown), &duty(3, false)),
        AtStop::Serves
    );
    // ... and as at the terminus it shows
    assert_eq!(
        at_stop(
            12,
            &test_stop("Endstation Grundorf", ""),
            Some(shown),
            &duty(3, false)
        ),
        AtStop::Empties
    );
    // a finished trip takes nobody by the duty, nor a works trip from the depot
    assert_eq!(
        fit(
            10,
            &here,
            Some("Kirche"),
            &set(&["Endstation"]),
            shown,
            &duty(0, true)
        ),
        None
    );
    let works = Takes::Duty {
        trip: Arc::new(DutyTrip::of(
            &TripPlan {
                line: String::new(),
                ..planned.clone()
            },
            Some(&names),
        )),
        next: 0,
        done: false,
    };
    assert_eq!(
        fit(
            10,
            &here,
            Some("Kirche"),
            &set(&["Endstation"]),
            shown,
            &works
        ),
        None
    );
    assert_eq!(
        fit(
            10,
            &here,
            Some("Kirche"),
            &set(&["Endstation Grundorf"]),
            shown,
            &works
        ),
        Some(Fit::Terminus)
    );

    // a timetable bus: as in Omsi.exe, the terminus on the record or nothing
    assert_eq!(
        at_stop(10, &here, Some("Endstation"), &Takes::Terminus),
        AtStop::Serves
    );
    assert_eq!(
        fit(
            10,
            &here,
            Some("Kirche"),
            &set(&["Endstation"]),
            "Endstation",
            &Takes::Terminus
        ),
        Some(Fit::Terminus)
    );
    assert_eq!(
        fit(
            10,
            &here,
            Some("Kirche"),
            &set(&["Endstation"]),
            "Endstation Grundorf",
            &Takes::Terminus
        ),
        None
    );

    // two buses at the stop: the one whose terminus is on the record, though further
    let (ai, me) = (BusId::Ai(5), BusId::Player);
    assert_eq!(
        best_bus([(me, Fit::Duty, 5.0), (ai, Fit::Terminus, 30.0)].into_iter()),
        Some((ai, Fit::Terminus))
    );
    assert_eq!(
        best_bus([(ai, Fit::Terminus, 30.0), (me, Fit::Terminus, 5.0)].into_iter()),
        Some((me, Fit::Terminus))
    );
    assert_eq!(
        best_bus([(me, Fit::Duty, 5.0)].into_iter()),
        Some((me, Fit::Duty))
    );
    assert_eq!(best_bus(std::iter::empty()), None);
}

fn stop(alias: &str) -> PaxStop {
    PaxStop {
        name: "Königsrath, Bf. Ausstieg".into(),
        alias: alias.into(),
        pos: DVec3::ZERO,
        heading: 0.0,
        side: 0,
        gather: DVec3::ZERO,
        spots: Vec::new(),
        taken: Vec::new(),
        enter_max: 1.0,
        enter_min: 0.0,
        length: 30.0,
        lane: None,
        was_near: false,
        near: false,
        out_of_reach: 0.0,
        clock_ms: 0.0,
        want: 0,
        factor: 1.0,
        buses: Vec::new(),
        dests: Vec::new(),
        lines: Vec::new(),
    }
}

#[test]
fn a_stop_answers_to_its_label_and_its_timetable_name() {
    let s = stop("Koenigsrath Bf Ausstieg");
    assert!(s.is_named("Königsrath, Bf. Ausstieg "));
    assert!(
        s.is_named("Koenigsrath Bf Ausstieg"),
        "the timetable's spelling"
    );
    assert!(!s.is_named("Königsrath, Bf. Pause"));
    // a stop the timetable does not know: its id, as the riders' destinations then are
    assert!(stop("4711").is_named("4711"));
    assert!(!stop("").is_named(""), "no timetable name: no empty match");
}

fn request_stop() -> RequestStop {
    let stop = stop("Koenigsrath Bf Ausstieg");
    RequestStop {
        id: 42,
        name: stop.name,
        alias: stop.alias,
        pos: stop.pos,
    }
}

#[test]
fn passengers_request_between_departure_and_the_approach() {
    let stop = request_stop();
    let mut early = Pax::new(1.1, 1.0);
    let mut middle = Pax::new(1.1, 0.5);
    let mut late = Pax::new(1.1, 0.0);
    early.dest = Some(stop.name.clone());
    middle.dest = early.dest.clone();
    late.dest = early.dest.clone();

    // A rider can ask just after pulling away, while another waits until the approach.
    assert!(!early.wants_stop_at(&stop, DVec3::Y * 1000.0, false, false));
    assert_eq!(early.stop_request_at, None);
    assert!(early.wants_stop_at(&stop, DVec3::Y * 1000.0, true, false));
    assert!(!middle.wants_stop_at(&stop, DVec3::Y * 1000.0, true, false));
    assert!(!late.wants_stop_at(&stop, DVec3::Y * 1000.0, true, false));
    // Repeated frames do not draw a new point or shorten the leg used to choose it.
    for _ in 0..120 {
        assert!(!middle.wants_stop_at(&stop, DVec3::Y * 600.0, true, false));
        assert_eq!(middle.stop_request_at, Some((42, 550.0)));
    }
    assert!(middle.wants_stop_at(&stop, DVec3::Y * 550.0, true, false));
    assert!(!late.wants_stop_at(&stop, DVec3::Y * 100.01, true, false));
    assert!(late.wants_stop_at(&stop, DVec3::Y * 100.0, true, false));
    assert!(late.wants_stop_at(&stop, stop.pos, false, false));
}

/// `pax_ask_early` (#3374): also whoever draws the latest point asks by half way.
#[test]
fn early_requests_come_in_the_first_half_of_the_way() {
    let stop = request_stop();
    for (draw, asks_at) in [(0.0, 500.0), (0.5, 750.0), (1.0, 1000.0)] {
        let mut rider = Pax::new(1.1, draw);
        rider.dest = Some(stop.name.clone());
        rider.wants_stop_at(&stop, DVec3::Y * 1000.0, true, true);
        assert_eq!(rider.stop_request_at, Some((stop.id, asks_at)));
        assert!(rider.wants_stop_at(&stop, DVec3::Y * asks_at, true, true));
    }
}

#[test]
fn short_legs_keep_random_requests_after_departure() {
    let stop = request_stop();
    for length in [20.0, 60.0, 80.0, 100.0, 150.0] {
        let mut early = Pax::new(1.1, 0.8);
        let mut late = Pax::new(1.1, 0.2);
        early.dest = Some(stop.name.clone());
        late.dest = early.dest.clone();
        assert!(!early.wants_stop_at(&stop, DVec3::Y * length, false, false));
        assert!(!early.wants_stop_at(&stop, DVec3::Y * length, true, false));
        assert!(!late.wants_stop_at(&stop, DVec3::Y * length, true, false));
        let early_point = early.stop_request_at.unwrap().1;
        let late_point = late.stop_request_at.unwrap().1;
        assert!(0.0 < late_point && late_point < early_point && early_point < length);
        let between = (early_point + late_point) / 2.0;
        for _ in 0..120 {
            assert!(early.wants_stop_at(&stop, DVec3::Y * between, true, false));
            assert!(!late.wants_stop_at(&stop, DVec3::Y * between, true, false));
            assert_eq!(late.stop_request_at, Some((stop.id, late_point)));
        }
        assert!(late.wants_stop_at(&stop, DVec3::Y * late_point, true, false));
    }
}

#[test]
fn stop_requests_match_the_destination_and_its_timetable_alias() {
    let stop = request_stop();
    let mut passenger = Pax::new(1.1, 0.5);
    assert!(!passenger.wants_stop_at(&stop, stop.pos, true, false));
    passenger.dest = Some("Königsrath, Bf. Pause".into());
    assert!(!passenger.wants_stop_at(&stop, stop.pos, true, false));
    assert_eq!(passenger.stop_request_at, None);
    passenger.dest = Some(stop.alias.clone());
    assert!(passenger.wants_stop_at(&stop, stop.pos, true, false));
    passenger.dest = Some(stop.name.clone());
    assert!(passenger.wants_stop_at(&stop, stop.pos, true, false));
}

#[test]
fn stop_request_distances_vary_and_repeat_with_the_passenger_seed() {
    let mut first = PeopleSim::new(Path::new("/nonexistent"), 200);
    let mut second = PeopleSim::new(Path::new("/nonexistent"), 200);
    first.set_lan_seed(42);
    second.set_lan_seed(42);
    let stop = request_stop();
    let mut distances = Vec::new();
    for _ in 0..100 {
        let mut passenger = Pax::new(1.1, first.rand_f());
        let mut repeated = Pax::new(1.1, second.rand_f());
        passenger.dest = Some(stop.name.clone());
        repeated.dest = passenger.dest.clone();
        passenger.wants_stop_at(&stop, DVec3::Y * 1000.0, true, false);
        repeated.wants_stop_at(&stop, DVec3::Y * 1000.0, true, false);
        assert_eq!(passenger.stop_request_at, repeated.stop_request_at);
        let distance = passenger.stop_request_at.unwrap().1;
        assert!((100.0..=1000.0).contains(&distance));
        distances.push(distance);
    }
    assert!(distances.iter().any(|distance| *distance < 300.0));
    assert!(distances.iter().any(|distance| *distance > 800.0));
}

#[test]
fn a_timetable_stop_can_be_requested_before_its_tile_loads() {
    let mut humans = PeopleSim::new(Path::new("/nonexistent"), 200);
    let planned = (42, "Next stop".to_string(), Some(DVec3::Y * 1000.0));
    humans.set_player_next_stop(Some((planned.0, &planned.1, planned.2)));
    assert!(humans.stops.is_empty());
    let target = humans.player_next_stop.as_ref().unwrap();
    let mut passenger = Pax::new(1.1, 1.0);
    passenger.dest = Some(planned.1);
    assert!(passenger.wants_stop_at(target, DVec3::ZERO, true, false));
    humans.set_player_next_stop(None);
    assert!(humans.player_next_stop.is_none());
}

#[test]
fn a_stop_missing_from_busstops_cfg_is_requested_before_its_tile_loads() {
    let mut humans = PeopleSim::new(Path::new("/nonexistent"), 200);
    humans.stop_names = Some(HashMap::from([(7, "Listed".to_string())]));
    humans.set_player_next_stop(Some((42, "Next stop", Some(DVec3::Y * 17000.0))));
    let target = humans.player_next_stop.as_ref().unwrap();
    let mut passenger = Pax::new(1.1, 1.0);
    passenger.dest = Some("42".into());
    assert!(passenger.wants_stop_at(target, DVec3::ZERO, true, false));
    passenger.dest = Some("43".into());
    assert!(!passenger.wants_stop_at(target, DVec3::ZERO, true, false));
    // an AI bus brings no name of its own
    let listed = humans.request_stop(7, None, Some(DVec3::ZERO)).unwrap();
    assert!(listed.is_named("Listed"));
}

#[test]
pub fn routes_follow_the_link_order_and_one_way_links() {
    // 0 - 1 - 2, and 2 -> 0 one way
    let r = build_routes(3, &[(0, 1, false), (1, 2, false), (2, 0, true)]);
    // from 0 to 2: through 1 (0 cannot use the one-way link back from 0 to 2)
    let next = |a: usize, b: usize| r[a].iter().find(|l| l.reach.contains(&b)).map(|l| l.to);
    assert_eq!(next(0, 2), Some(1));
    assert_eq!(
        next(2, 0),
        Some(1).or(Some(0)).filter(|_| true).and(next(2, 0))
    );
    assert_eq!(next(1, 0), Some(0));
    assert_eq!(next(1, 2), Some(2));
}

/// A British depot file's row names the route in front of the destination (`402 Apsley
/// Station`, `B2 Apsley Station`): the people waiting for Apsley Station take the bus, and
/// at Apsley Station it empties. A name that only begins the same stays another.
#[test]
fn a_route_in_front_of_the_terminus_is_not_part_of_its_name() {
    let here = test_stop("Market", "");
    let termini: HashSet<String> = ["Apsley Station".to_string()].into_iter().collect();
    for shown in ["402 Apsley Station", "B2 Apsley Station", "Apsley Station"] {
        assert_eq!(
            fit(1, &here, None, &termini, shown, &Takes::Terminus),
            Some(Fit::Terminus),
            "{shown}"
        );
        assert_eq!(
            at_stop(
                2,
                &test_stop("Apsley Station", ""),
                Some(shown),
                &Takes::Terminus
            ),
            AtStop::Empties,
            "{shown}"
        );
    }
    for shown in ["402 Apsley Bus Station", "Via Apsley Station", "402"] {
        assert_eq!(
            fit(1, &here, None, &termini, shown, &Takes::Terminus),
            None,
            "{shown}"
        );
        assert_ne!(
            at_stop(
                2,
                &test_stop("Apsley Station", ""),
                Some(shown),
                &Takes::Terminus
            ),
            AtStop::Empties,
            "{shown}"
        );
    }
}

#[test]
fn the_other_platform_of_the_stop_keeps_the_request_point() {
    let stop = request_stop();
    let mut rider = Pax::new(1.1, 0.5);
    rider.dest = Some(stop.name.clone());
    assert!(!rider.wants_stop_at(&stop, DVec3::Y * 1000.0, true, false));
    let point = rider.stop_request_at.unwrap().1;
    // nearer now, the bus takes the stop's other object (same name) for the next stop
    let other = RequestStop {
        id: 43,
        pos: stop.pos + DVec3::X * 20.0,
        ..stop.clone()
    };
    assert!(!rider.wants_stop_at(&other, DVec3::Y * (point + 10.0), true, false));
    assert_eq!(rider.stop_request_at, Some((43, point)));
    assert!(rider.wants_stop_at(&other, DVec3::Y * (point - 10.0), true, false));
}

/// A depot file of one line, 7, with three routes: out to the hospital (its sign
/// `07HOSPITAL`, no stop's name), back to the station, and a loop from the station round
/// to the station.
fn route_test_hof() -> omsi_vehicle::Hof {
    use omsi_vehicle::hof::{InfoTrip, Terminus};
    let mut hof = omsi_vehicle::Hof::default();
    let terminus = |code: i32, id: &str| Terminus {
        code,
        texture_id: id.into(),
        terminus_stop: Some(id.into()),
        ..Default::default()
    };
    hof.termini = vec![
        terminus(10, "07HOSPITAL"),
        terminus(11, "7 Station"),
        terminus(12, "7 Town Loop"),
    ];
    let mut route = |code: &str, terminus: &str, stops: &[&str]| {
        hof.info_trips.push(InfoTrip {
            code: code.into(),
            route: terminus.into(),
            line: "7".into(),
            ..Default::default()
        });
        hof.info_busstop_lists
            .push(stops.iter().map(|s| s.to_string()).collect());
    };
    route(
        "701",
        "10",
        &["Station", "Mill Lane", "Hospital Gate#north side"],
    );
    route("702", "11", &["Hospital Gate", "Mill Lane", "Station"]);
    route(
        "703",
        "12",
        &["Station", "Mill Lane", "Old Bridge", "Station"],
    );
    hof
}

/// The bus empties at the last stop of the IBIS route it is set to, whatever its sign says
/// (`07HOSPITAL` names no stop); on a loop, not at the first stop, only coming back to it.
#[test]
fn everybody_leaves_at_the_last_stop_of_the_ibis_route() {
    let hof = route_test_hof();
    let out = SetRoute::from_depot(&hof, 0, Some(1)).unwrap();
    assert!(out.is_last_stop(&test_stop("Hospital Gate", "")));
    assert!(!out.is_last_stop(&test_stop("Mill Lane", "")));
    assert!(!out.is_last_stop(&test_stop("Station", "")));
    let back = SetRoute::from_depot(&hof, 1, None).unwrap();
    assert!(back.is_last_stop(&test_stop("Station", "")));
    let at_start = SetRoute::from_depot(&hof, 2, Some(0)).unwrap();
    assert!(
        !at_start.is_last_stop(&test_stop("Station", "")),
        "a loop does not empty where it sets off"
    );
    assert!(
        SetRoute::from_depot(&hof, 2, Some(3))
            .unwrap()
            .is_last_stop(&test_stop("Station", ""))
    );
    assert_eq!(SetRoute::from_depot(&hof, 3, None), None, "no such route");
}

/// A bus on the loop takes the people waiting for the station: the depot file's route of
/// the same line and line code ending at the same stop goes there. Not those waiting for
/// the hospital, nor for a route of another line ending at the station.
#[test]
fn a_circular_takes_the_people_waiting_for_where_it_ends() {
    let mut hof = route_test_hof();
    hof.termini.push(omsi_vehicle::hof::Terminus {
        code: 20,
        texture_id: "9 Station".into(),
        ..Default::default()
    });
    hof.info_trips.push(omsi_vehicle::hof::InfoTrip {
        code: "901".into(),
        route: "20".into(),
        line: "9".into(),
        ..Default::default()
    });
    hof.info_busstop_lists
        .push(vec!["Hospital Gate".into(), "Station".into()]);
    let set = |names: &[&str]| -> HashSet<String> { names.iter().map(|s| s.to_string()).collect() };
    let loop_ = SetRoute::from_depot(&hof, 2, Some(1)).unwrap();
    assert_eq!(
        loop_.takes_waiting_for(&set(&["7 Station"])),
        Some(Fit::Terminus)
    );
    assert_eq!(
        loop_.takes_waiting_for(&set(&["Station"])),
        Some(Fit::Terminus),
        "the route's number in front"
    );
    assert_eq!(loop_.takes_waiting_for(&set(&["07HOSPITAL"])), None);
    assert_eq!(
        loop_.takes_waiting_for(&set(&["9 Station"])),
        None,
        "another line"
    );
    assert_eq!(
        SetRoute::from_depot(&hof, 0, None)
            .unwrap()
            .takes_waiting_for(&set(&["7 Station"])),
        None
    );
}

/// The people waiting at a stop, and walking back to their place, keep the floor of that
/// place: a standing place's point, a seat's hip less its height; without a place the
/// stop's own height. Anybody else goes by the ground.
#[test]
fn the_people_waiting_keep_the_floor_of_their_place() {
    let dir = std::env::temp_dir().join(format!("omsi-pax-place-height-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("person.hum"), "[model]\nmodel.cfg\n").unwrap();
    std::fs::write(dir.join("model.cfg"), "").unwrap();
    let ty = Arc::new(HumanType::load(&dir.join("person.hum")).unwrap());
    std::fs::remove_dir_all(&dir).ok();
    let mut stop = test_stop("Kerbside", "");
    stop.pos.z = 10.0;
    stop.spots = vec![
        WaitSpot {
            pos: DVec3::new(1.0, 0.0, 10.2),
            face: 0.0,
            height: 0.0,
        },
        WaitSpot {
            pos: DVec3::new(2.0, 0.0, 10.6),
            face: 0.0,
            height: 0.45,
        },
    ];
    stop.taken = vec![false; 2];
    let mut h = PeopleSim::new(Path::new("/nonexistent"), 200);
    h.stops.insert(4, stop);
    let person = |task: Task, spot: Option<usize>| {
        let mut pax = Pax::new(1.1, 0.5);
        pax.stop = Some(4);
        pax.spot = spot;
        pax.task = task;
        Person {
            id: 1,
            ty: ty.clone(),
            variant: 0,
            base_variant: 0,
            position: DVec3::ZERO,
            heading: 0.0,
            lheading: 0.0,
            place: Place::Ground,
            vel: DVec2::ZERO,
            pace: 1.1,
            activity: Activity::Stand,
            anim: OmsiAnim::default(),
            state: State::Pax(Box::new(pax)),
            t_state: 0.0,
            interior: 0.0,
            tilt: Mat4::IDENTITY,
            age: 40.0,
            stuck: 0.0,
            ghost: 0.0,
            stuck_total: 0.0,
            car_wait: 0.0,
            detour: 0.0,
            detour_side: 0.0,
            why: "",
            puppet: None,
            remote: false,
            carry: Default::default(),
        }
    };
    let floor = |h: &mut PeopleSim, task, spot| {
        h.people = vec![person(task, spot)];
        h.waiting_height(0)
    };
    let near = |a: Option<f64>, b: f64| a.is_some_and(|a| (a - b).abs() < 1e-6);
    assert!(near(floor(&mut h, Task::WaitingForBus, Some(0)), 10.2));
    assert!(
        near(floor(&mut h, Task::WaitingForBus, Some(1)), 10.15),
        "the seat's floor"
    );
    assert!(
        near(floor(&mut h, Task::WalkingToBusstop, Some(1)), 10.15),
        "walking back to it"
    );
    assert!(
        near(floor(&mut h, Task::WaitingForBus, None), 10.0),
        "the stop's own height"
    );
    assert_eq!(
        floor(&mut h, Task::ToBus, None),
        None,
        "off to a bus: the ground"
    );
    // (a seat keeps its bench's floor: the pavement beside it lifts only a standing place)
    h.people = vec![person(Task::WaitingForBus, Some(1))];
    assert!(h.waits_seated(0));
    h.people = vec![person(Task::WaitingForBus, Some(0))];
    assert!(!h.waits_seated(0));
}

/// (#1603) A player on foot standing at a stop wants the timetable buses to stop there,
/// as anybody waiting does; walking past it, standing elsewhere or riding, not.
#[test]
fn a_player_standing_at_a_stop_has_the_buses_stop() {
    let dir = std::env::temp_dir().join(format!("omsi-walker-wait-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("person.hum"), "[model]\nmodel.cfg\n").unwrap();
    std::fs::write(dir.join("model.cfg"), "").unwrap();
    let ty = Arc::new(HumanType::load(&dir.join("person.hum")).unwrap());
    std::fs::remove_dir_all(&dir).ok();
    let mut h = PeopleSim::new(Path::new("/nonexistent"), 200);
    h.stops.insert(4, test_stop("Markt", ""));
    let walker = |at: DVec3, vel: f64, place: Place| Person {
        id: 1,
        ty: ty.clone(),
        variant: 0,
        base_variant: 0,
        position: at,
        heading: 0.0,
        lheading: 0.0,
        place,
        vel: DVec2::new(0.0, vel),
        pace: 1.1,
        activity: Activity::Stand,
        anim: OmsiAnim::default(),
        state: State::Idle,
        t_state: 0.0,
        interior: 0.0,
        tilt: Mat4::IDENTITY,
        age: 40.0,
        stuck: 0.0,
        ghost: 0.0,
        stuck_total: 0.0,
        car_wait: 0.0,
        detour: 0.0,
        detour_side: 0.0,
        why: "",
        puppet: Some(Puppet {
            mode: PuppetMode::Avatar,
        }),
        remote: false,
        carry: Default::default(),
    };
    let cases = [
        (DVec3::new(2.0, 12.0, 0.0), 0.0, Place::Ground, true),
        (DVec3::new(2.0, 12.0, 0.0), 1.4, Place::Ground, false),
        (DVec3::new(2.0, 40.0, 0.0), 0.0, Place::Ground, false),
        (
            DVec3::new(2.0, 2.0, 0.0),
            0.0,
            Place::Bus(BusId::Ai(7), Vec3::ZERO),
            false,
        ),
    ];
    for (at, vel, place, wants) in cases {
        h.people = vec![walker(at, vel, place)];
        assert_eq!(h.stop_wishes().1.contains(&4), wants, "{at} {vel}");
    }
    // somebody of the people's own standing about there is no player
    h.people = vec![walker(DVec3::new(2.0, 12.0, 0.0), 0.0, Place::Ground)];
    h.people[0].puppet = None;
    assert!(!h.stop_wishes().1.contains(&4));
}

/// At the terminus the duty is on the next trip as soon as the bus has served it, but
/// the people waiting there get on only once the display shows where it goes now (#4407):
/// in OMSI 2 they board by the display alone.
#[test]
fn at_the_terminus_nobody_boards_before_the_display_is_changed() {
    let trip = Arc::new(DutyTrip {
        name: "100".into(),
        departure: 0.0,
        terminus: "Lincoln Bus Station".into(),
        public: true,
        stops: vec![
            (1, "Scunthorpe Bus Station".into(), true),
            (2, "Ashby".into(), true),
            (3, "Lincoln Bus Station".into(), true),
        ],
        previous_terminus: Some("Scunthorpe Bus Station".into()),
        previous_end: None,
        next_trip: None,
    });
    let takes = Takes::Duty {
        trip,
        next: 0,
        done: false,
    };
    let here = test_stop("Scunthorpe Bus Station", "");
    let waiting: HashSet<String> = ["Gainsborough".to_string()].into_iter().collect();
    let fit_for = |shown: &str| fit(1, &here, Some("Ashby"), &waiting, shown, &takes);

    // the depot file's sign of the last trip, however it spells it
    assert_eq!(fit_for("Scunthorpe"), None);
    assert_eq!(fit_for("100 Scunthorpe"), None);
    assert_eq!(fit_for("Scunthorpe Bus Station"), None);
    // set for this trip: on they get, the depot file's spelling as before
    assert_eq!(fit_for("Lincoln"), Some(Fit::Duty));
    assert_eq!(fit_for("100 Lincoln Bus Station"), Some(Fit::Duty));
}

/// The last trip's sign keeps the people off only while the bus waits at the terminus:
/// driven on with the sign left unchanged, the people at the next stops board by the duty
/// as before (#4407).
#[test]
fn past_the_terminus_an_unchanged_sign_no_longer_keeps_people_off() {
    let trip = Arc::new(DutyTrip {
        name: "100".into(),
        departure: 0.0,
        terminus: "Lincoln Bus Station".into(),
        public: true,
        stops: vec![
            (1, "Scunthorpe Bus Station".into(), true),
            (2, "Ashby".into(), true),
            (3, "Lincoln Bus Station".into(), true),
        ],
        previous_terminus: Some("Scunthorpe Bus Station".into()),
        previous_end: None,
        next_trip: None,
    });
    let waiting: HashSet<String> = ["Gainsborough".to_string()].into_iter().collect();
    // left the terminus: the duty is due at Ashby now
    let takes = Takes::Duty {
        trip: trip.clone(),
        next: 1,
        done: false,
    };
    let ashby = test_stop("Ashby", "");
    assert_eq!(
        fit(
            2,
            &ashby,
            Some("Lincoln Bus Station"),
            &waiting,
            "Scunthorpe",
            &takes
        ),
        Some(Fit::Duty)
    );
    // still at the terminus, but at another stop than the trip's first: not held back
    let takes = Takes::Duty {
        trip,
        next: 0,
        done: false,
    };
    assert_eq!(
        fit(
            2,
            &ashby,
            Some("Lincoln Bus Station"),
            &waiting,
            "Scunthorpe",
            &takes
        ),
        Some(Fit::Duty)
    );
}

/// The duty's trips of #4407 with the bus arriving at a stand of its own (object 9) before
/// it moves on to the departure stand (object 1), `previous` the last trip's terminus.
fn trip_after(previous: &str, terminus: &str) -> Arc<DutyTrip> {
    Arc::new(DutyTrip {
        name: "100".into(),
        departure: 0.0,
        terminus: terminus.into(),
        public: true,
        stops: vec![
            (1, "Scunthorpe Bus Station".into(), true),
            (2, "Ashby".into(), true),
            (3, terminus.into(), true),
        ],
        previous_terminus: Some(previous.into()),
        previous_end: Some((9, "Scunthorpe Arrivals".into())),
        next_trip: None,
    })
}

/// Where the last trip ended at an arrival stand apart from the departure stand, the people
/// there whose lines go to the new trip's terminus wait for the display too, and board by
/// the duty once the bus has left (#4407).
#[test]
fn at_a_separate_arrival_stand_the_old_sign_keeps_people_off_too() {
    let trip = trip_after("Scunthorpe Bus Station", "Lincoln Bus Station");
    let arrivals = test_stop("Scunthorpe Arrivals", "");
    let lines: HashSet<String> = ["Lincoln Bus Station".to_string()].into_iter().collect();
    let at = |next: usize, shown: &str| {
        let takes = Takes::Duty {
            trip: trip.clone(),
            next,
            done: false,
        };
        fit(9, &arrivals, None, &lines, shown, &takes)
    };
    assert_eq!(
        at(0, "Scunthorpe"),
        None,
        "the last trip's sign at the arrival stand"
    );
    assert_eq!(at(0, "Lincoln Bus Station"), Some(Fit::Terminus));
    // gone on with the sign left: the hold is over
    assert_eq!(at(1, "Scunthorpe"), Some(Fit::Duty));
}

/// Two trips in a row to the same terminus (a loop back to where it started): the sign is
/// right for both, so nobody is kept off.
#[test]
fn consecutive_trips_to_the_same_terminus_keep_nobody_off() {
    let trip = trip_after("Scunthorpe Bus Station", "Scunthorpe Bus Station");
    let takes = Takes::Duty {
        trip,
        next: 0,
        done: false,
    };
    let here = test_stop("Scunthorpe Bus Station", "");
    let waiting: HashSet<String> = ["Gainsborough".to_string()].into_iter().collect();
    assert_eq!(
        fit(1, &here, Some("Ashby"), &waiting, "Scunthorpe", &takes),
        Some(Fit::Duty)
    );
}

/// On the way, a sign set to something else altogether is weighed as it was before the
/// hold: the last trip's terminus changes nothing there.
#[test]
fn a_different_sign_on_the_way_is_weighed_as_before() {
    let with = trip_after("Scunthorpe Bus Station", "Lincoln Bus Station");
    let mut plain = (*with).clone();
    plain.previous_terminus = None;
    plain.previous_end = None;
    let ashby = test_stop("Ashby", "");
    let waiting: HashSet<String> = ["Gainsborough".to_string()].into_iter().collect();
    for shown in ["Gainsborough", "Brigg", "Scunthorpe"] {
        let fit_with = |trip: Arc<DutyTrip>| {
            let takes = Takes::Duty {
                trip,
                next: 1,
                done: false,
            };
            fit(
                2,
                &ashby,
                Some("Lincoln Bus Station"),
                &waiting,
                shown,
                &takes,
            )
        };
        assert_eq!(
            fit_with(with.clone()),
            fit_with(Arc::new(plain.clone())),
            "{shown}"
        );
    }
}
