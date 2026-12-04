use super::{ai_context, apply_ai_context};
use omsi_lan::mirror::relative_to_roots;
use std::path::{Path, PathBuf};

#[test]
fn client_ai_has_schedule_and_all_system_values_before_init_and_frame() {
    let mut script = String::from("{init}\n");
    let mut vars = String::from(
        "schedule_active\ninit_active\ninit_count\ninit_index\ninit_delay\ninit_term\ninit_arr\ninit_dep\nframe_active\nframe_index\n",
    );
    for (i, sys) in omsi_script::SysVar::ALL.into_iter().enumerate() {
        script.push_str(&format!("(L.S.{}) (S.L.sys_{i})\n", sys.name()));
        vars.push_str(&format!("sys_{i}\n"));
    }
    script.push_str("(L.L.schedule_active) (S.L.init_active)\n(M.V.GetTTBusstopCount) (S.L.init_count)\n(M.V.GetTTBusstopIndex) (S.L.init_index)\n(M.V.GetTTDelay) (S.L.init_delay)\n(M.V.GetTTTerminusIndex) (S.L.init_term)\n0 (M.V.GetTTBusstopArr) (S.L.init_arr)\n1 (M.V.GetTTBusstopDep) (S.L.init_dep)\n(M.V.GetTTLineString) (S.$.init_line)\n1 (M.V.GetTTBusstopName) (S.$.init_stop)\n{end}\n{frame_ai}\n(L.L.schedule_active) (S.L.frame_active)\n(M.V.GetTTBusstopIndex) (S.L.frame_index)\n{end}\n");
    let template =
        crate::schedule::tests::script_test_vehicle(&script, &vars, "init_line\ninit_stop\n");
    let mut owner = omsi_sim::VehicleHost::new(Default::default());
    owner.clock.set_date(2024, 3, 1);
    owner.clock.time = 23.0 * 3600.0;
    owner.clock.run_time = 1234.0;
    owner.temperature = -8.0;
    owner.abs_humidity = 7.25;
    owner.precip_type = 2.0;
    owner.precip_rate = 0.8;
    owner.sun_alt = -10.0;
    owner.coll_pos = [1.0, 2.0, 3.0];
    owner.coll_energy = 4.0;
    owner.mouse = (0.2, 0.3);
    owner.schedule_active = 1.0;
    owner.tt_line = "042".into();
    owner.tt_stops = vec![
        ("First".into(), 100.0, 120.0),
        ("Repeated".into(), 200.0, 220.0),
    ];
    owner.tt_stop_ids = vec![7, 7];
    owner.tt_busstop_index = 1;
    owner.tt_terminus_index = 3;
    owner.tt_delay = -12.5;
    let snapshot = ai_context(&owner);
    let mut receiver = omsi_net::ai_context::Receiver::default();
    let (_, snapshot) = receiver
        .receive(
            &snapshot.packet(omsi_net::PROTOCOL as u8, 7, 1, 0).unwrap(),
            omsi_net::PROTOCOL as u8,
        )
        .unwrap();
    let mut host = omsi_sim::VehicleHost::new(Default::default());
    apply_ai_context(&mut host, &snapshot);
    let mut v = omsi_sim::VehicleInstance::new(template.ty.clone(), host);
    assert_eq!(v.var("init_active"), Some(1.0));
    assert_eq!(v.var("init_count"), Some(2.0));
    assert_eq!(v.var("init_index"), Some(1.0));
    assert_eq!(v.var("init_delay"), Some(-12.5));
    assert_eq!(v.var("init_term"), Some(3.0));
    assert_eq!(v.var("init_arr"), Some(100.0));
    assert_eq!(v.var("init_dep"), Some(220.0));
    assert_eq!(v.str_var("init_line"), "042");
    assert_eq!(v.str_var("init_stop"), "Repeated");
    for (i, value) in snapshot.system.iter().enumerate() {
        assert_eq!(
            v.var(&format!("sys_{i}")),
            Some(*value),
            "{}",
            omsi_script::SysVar::ALL[i].name()
        );
    }
    v.update_ai(0.025, &Default::default());
    assert_eq!(v.var("frame_active"), Some(1.0));
    assert_eq!(v.var("frame_index"), Some(1.0));
    assert_eq!(v.host.clock.timegap, 0.025);
    assert!(v.host.clock.run_time > 1234.0);
    apply_ai_context(&mut v.host, &omsi_net::ai_context::Context::default());
    v.update_ai(0.025, &Default::default());
    assert_eq!(v.var("frame_active"), Some(0.0));
    assert!(v.host.tt_stops.is_empty());
}

#[test]
fn a_file_is_named_relative_to_the_deepest_root_holding_it() {
    // the content folder first, the OMSI 2 folder inside it after (a server's layout)
    let roots = [
        PathBuf::from("/srv/openOMSI"),
        PathBuf::from("/srv/openOMSI/OMSI 2"),
    ];
    let golf = Path::new("/srv/openOMSI/OMSI 2/Vehicles/VW_Golf_2/ai_vw_golf_2.bus");
    assert_eq!(
        relative_to_roots(golf, &roots).as_deref(),
        Some("Vehicles/VW_Golf_2/ai_vw_golf_2.bus")
    );
    // a mod in the content folder itself stays relative to that
    let m = Path::new("/srv/openOMSI/Vehicles/Mod/mod.bus");
    assert_eq!(
        relative_to_roots(m, &roots).as_deref(),
        Some("Vehicles/Mod/mod.bus")
    );
    assert_eq!(
        relative_to_roots(Path::new("/elsewhere/x.bus"), &roots),
        None
    );
}

/// The host's bus to U Ruhleben (row 2) shows U Ruhleben on ours too, not Machandelweg
/// (row 1), whose sign has RUHLEBEN on its second line.
#[test]
fn a_hosts_timetable_bus_shows_the_row_it_was_given() {
    let t = |code: i32, id: &str, s: &[&str]| omsi_vehicle::hof::Terminus {
        code,
        texture_id: id.into(),
        strings: s.iter().map(|x| x.to_string()).collect(),
        ..Default::default()
    };
    let hof = omsi_vehicle::Hof {
        termini: vec![
            t(0, "Empty", &[""]),
            t(194, "Machandelweg", &["MACHANDELWEG", "RUHLEBEN"]),
            t(282, "U Ruhleben", &["RUHLEBEN", "U-BAHNHOF"]),
        ],
        ..Default::default()
    };
    let mut v = crate::schedule::tests::script_test_vehicle(
        "{frame}\n{end}\n",
        "AI_target_index\nIBIS_TerminusIndex\nIBIS_TerminusCode\n",
        "SetLineTo\n",
    );
    super::show_car_destination(&mut v, Some(&hof), "5", "#2");
    assert_eq!(
        (v.var("AI_target_index"), v.var("IBIS_TerminusCode")),
        (Some(2.0), Some(282.0))
    );
    assert_eq!(v.str_var("SetLineTo"), "5");
    // no such row, or no depot file: nothing changes
    super::show_car_destination(&mut v, Some(&hof), "5", "#7");
    super::show_car_destination(&mut v, None, "5", "#1");
    assert_eq!(v.var("AI_target_index"), Some(2.0));
}

/// What the host tells of a timetable bus holds the fleet number and plate it drew and its
/// depot file by name: a player's copy showed no number and read the destination's row in
/// a depot file of its own choosing.
#[test]
fn a_hosts_bus_tells_its_number_plate_and_depot_file() {
    let mut v = crate::schedule::tests::script_test_vehicle(
        "{frame}\n{end}\n",
        "AI_target_index\n",
        "SetLineTo\nnumber\nident\n",
    );
    for (name, text) in [
        ("SetLineTo", "8022-10"),
        ("number", "80.849"),
        ("ident", "EMT-1234"),
    ] {
        let i = v.ty.program.str_var(name).unwrap();
        v.state.str_vars[i as usize] = text.into();
    }
    assert!(v.set_var("AI_target_index", 4.0));
    v.host.hof = Some(std::sync::Arc::new(omsi_vehicle::Hof {
        path: PathBuf::from("Vehicles/Torino/Brigadeiro Sampaio.hof"),
        ..Default::default()
    }));
    let m = super::car_meta(&v);
    assert_eq!((m.line.as_str(), m.destination.as_str()), ("8022-10", "#4"));
    assert_eq!(
        (m.number.as_str(), m.ident.as_str(), m.hof.as_str()),
        ("80.849", "EMT-1234", "Brigadeiro Sampaio")
    );
    v.host.hof = None;
    assert_eq!(super::car_meta(&v).hof, "", "no depot file: none named");
}

/// #4266 with #4128: a native host with two clients far apart, one driving and one on foot
/// well away from any bus, keeps the traffic and the waiting passengers round each of them
/// where that player is - the driver at its bus, the walker where the walker is, not at a
/// bus it left - and makes no car come or go in front of either. Real sockets on the
/// loopback: the poses as the host has them from the wire.
#[test]
fn a_host_keeps_the_world_round_each_client_driving_or_on_foot() {
    use omsi_net::{FLAG_VEHICLE, LanSession, Pose, Walker};
    use std::time::{Duration, Instant};
    let mut host = LanSession::host(0, "host", Default::default(), false).unwrap();
    let address = format!("127.0.0.1:{}", host.local_addr().unwrap().port());
    let join = |name: &str| {
        LanSession::join(&address, name, Default::default(), Duration::from_secs(1)).unwrap()
    };
    let (mut driver, mut walker) = (join("driver"), join("walker"));
    let bus_at = [1200.0, -800.0, 3.0];
    let left_at = [10.0, 20.0, 0.0];
    let on_foot = [-2500.0, 1500.0, 1.0];
    let driving = Pose {
        bus: "Vehicles/MAN_NL_NG/MAN_GN92_main.bus".into(),
        flags: FLAG_VEHICLE,
        x: bus_at[0],
        y: bus_at[1],
        z: bus_at[2],
        heading: 90.0,
        ..Default::default()
    };
    let walking = Pose {
        x: left_at[0],
        y: left_at[1],
        z: left_at[2],
        walker: Some(Walker {
            x: on_foot[0],
            y: on_foot[1],
            z: on_foot[2],
            heading: 180.0,
            ..Default::default()
        }),
        ..Default::default()
    };
    let mine = Pose::default();
    let deadline = Instant::now() + Duration::from_secs(10);
    while host.peers().filter(|p| p.has_pose).count() < 2 {
        assert!(
            Instant::now() < deadline,
            "the host never had both clients' poses"
        );
        host.tick(0.01, &mine);
        driver.tick(0.01, &driving);
        walker.tick(0.01, &walking);
        std::thread::sleep(Duration::from_millis(5));
    }
    let root = std::env::temp_dir().join(format!(
        "openomsi-lan-whereabouts-{}-{}",
        std::process::id(),
        host.session
    ));
    let map = root.join("maps/test/global.cfg");
    std::fs::create_dir_all(map.parent().unwrap()).unwrap();
    std::fs::write(&map, "[name]\nWhereabouts\n").unwrap();
    let world = crate::scene::World::open(&root, &map, 20261129).unwrap();
    let mut traffic = crate::traffic::Traffic::new(&root, &world, 0).unwrap();
    let mut view = crate::view_sync::people::PeopleView::new();
    let mut humans = crate::humans::Humans::new(&root, &mut view);
    super::LanWorld::default().host(&mut host, 0.01, Some(&mut traffic), Some(&mut humans), None);
    let places = |centers: &[glam::DVec3]| {
        let mut v: Vec<[i64; 3]> = centers
            .iter()
            .map(|c| [c.x.round() as i64, c.y.round() as i64, c.z.round() as i64])
            .collect();
        v.sort_unstable();
        v
    };
    let want = vec![[-2500, 1500, 1], [1200, -800, 3]];
    assert_eq!(places(&traffic.lan_centers), want, "the traffic's centres");
    assert_eq!(places(&humans.lan_centers), want, "the passengers' centres");
    assert_eq!(traffic.lan_eyes.len(), 2, "one view for each client");
    drop((traffic, humans, world));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn world_interest_follows_walker_away_from_own_vehicle() {
    let mut p = omsi_net::Pose::default();
    assert!(super::peer_view(&p).is_none());
    p.walker = Some(omsi_net::Walker {
        x: 1500.0,
        y: 900.0,
        z: 5.0,
        heading: 90.0,
        aboard: Some(omsi_net::Aboard {
            owner: 1,
            ..Default::default()
        }),
        ..Default::default()
    });
    assert_eq!(
        super::peer_view(&p),
        Some((glam::DVec3::new(1500.0, 900.0, 5.0), 90.0))
    );
    p.flags |= omsi_net::FLAG_VEHICLE;
    p.bus = "test.bus".into();
    p.x = -100.0;
    p.y = -200.0;
    p.z = 3.0;
    p.heading = 45.0;

    assert!(p.has_vehicle());
    assert_eq!(
        super::peer_view(&p),
        Some((glam::DVec3::new(1500.0, 900.0, 5.0), 90.0))
    );

    p.walker.as_mut().unwrap().x = f64::NAN;
    assert_eq!(
        super::peer_view(&p),
        Some((glam::DVec3::new(-100.0, -200.0, 3.0), 45.0))
    );
}

#[test]
fn relayed_riders_follow_bus_not_walker() {
    use super::*;

    let owner = 1;
    let mut pose = omsi_net::Pose::default();
    pose.id = owner;
    pose.flags |= omsi_net::FLAG_VEHICLE;
    pose.bus = "test.bus".into();
    pose.x = 0.0;
    pose.y = 0.0;
    pose.z = 0.0;
    pose.walker = Some(omsi_net::Walker {
        x: 2000.0,
        y: 0.0,
        z: 0.0,
        heading: 0.0,
        ..Default::default()
    });

    assert!(pose.has_vehicle());
    let walker_at = peer_view(&pose).unwrap().0;
    assert_eq!(walker_at, DVec3::new(2000.0, 0.0, 0.0));
    let vehicle_positions = [(owner, DVec3::new(pose.x, pose.y, pose.z))];

    let rider = PersonState {
        id: 7,
        activity: NetActivity::Sit,
        place: PersonPlace::Aboard {
            bus: nw::PLAYER_BUS | owner,
            x: 0.5,
            y: 1.0,
            z: 0.0,
            heading: 0.0,
            seat: Some(2),
        },
    };
    let mut track = Track {
        samples: Vec::new(),
        heard: Instant::now(),
    };
    track.push(0.0, rider);
    let mut up = Upstream::default();
    up.tracks.insert(7, track);
    up.ids.insert(7, (1 << 29) + 7);
    up.files.insert(7, "test.hum".into());
    let mut ups = HashMap::new();
    ups.insert(owner, up);

    let mut others = Vec::new();
    gather_relayed_people(
        &ups,
        &vehicle_positions,
        2,
        DVec3::new(100.0, 0.0, 0.0),
        &mut others,
    );
    assert_eq!(others.len(), 1);
    let (state, file) = &others[0];
    assert_eq!(state.id, RELAYED | 7);
    assert_eq!(file.as_str(), "test.hum");
    assert!(matches!(state.activity, NetActivity::Sit));
    match state.place {
        PersonPlace::Aboard {
            bus,
            x,
            y,
            z,
            heading,
            seat,
        } => {
            assert_eq!(bus, nw::PLAYER_BUS | owner);
            assert_eq!((x, y, z, heading), (0.5, 1.0, 0.0, 0.0));
            assert_eq!(seat, Some(2));
        }
        _ => panic!("relayed rider is no longer aboard the bus"),
    }

    others.clear();
    gather_relayed_people(
        &ups,
        &vehicle_positions,
        3,
        walker_at + DVec3::new(100.0, 0.0, 0.0),
        &mut others,
    );
    assert!(others.is_empty());
}

#[test]
fn streaming_avoids_duplicate_vehicle_fallback() {
    use super::*;

    let mut pose = omsi_net::Pose::default();
    pose.flags |= omsi_net::FLAG_VEHICLE;
    pose.bus = "test.bus".into();
    pose.x = 100.0;
    pose.y = 200.0;
    pose.z = 0.0;

    pose.walker = Some(omsi_net::Walker {
        x: 2000.0,
        y: 1000.0,
        z: 0.0,
        ..Default::default()
    });

    let walker = DVec3::new(2000.0, 1000.0, 0.0);
    let vehicle = DVec3::new(100.0, 200.0, 0.0);

    assert_eq!(peer_streaming_center(&pose, true), Some(walker));
    assert_eq!(peer_streaming_center(&pose, false), Some(walker));

    pose.walker.as_mut().unwrap().x = f64::NAN;

    assert_eq!(peer_streaming_center(&pose, true), None);
    assert_eq!(peer_streaming_center(&pose, false), Some(vehicle));

    pose.flags &= !omsi_net::FLAG_VEHICLE;

    assert_eq!(peer_streaming_center(&pose, false), None);
}

#[test]
fn host_position_buffers_are_reused() {
    use super::*;

    let mut viewers = Vec::new();
    let mut vehicle_positions = Vec::new();

    let mut owner = omsi_net::Pose::default();
    owner.id = 1;
    owner.flags |= omsi_net::FLAG_VEHICLE;
    owner.bus = "test.bus".into();
    owner.x = 100.0;
    owner.y = 200.0;

    owner.walker = Some(omsi_net::Walker {
        x: 2000.0,
        y: 1000.0,
        z: 0.0,
        heading: 90.0,
        ..Default::default()
    });

    let mut other = omsi_net::Pose::default();
    other.id = 2;
    other.flags |= omsi_net::FLAG_VEHICLE;
    other.bus = "test.bus".into();
    other.x = 300.0;

    refresh_host_positions([&owner, &other], &mut viewers, &mut vehicle_positions);

    assert_eq!(viewers.len(), 2);
    assert_eq!(vehicle_positions.len(), 2);

    assert_eq!(viewers[0], (1, DVec3::new(2000.0, 1000.0, 0.0), 90.0));

    assert_eq!(vehicle_positions[0], (1, DVec3::new(100.0, 200.0, 0.0)));

    let viewer_capacity = viewers.capacity();
    let vehicle_capacity = vehicle_positions.capacity();

    owner.walker.as_mut().unwrap().x = 2500.0;
    owner.x = 150.0;

    refresh_host_positions([&owner], &mut viewers, &mut vehicle_positions);

    assert_eq!(viewers.len(), 1);
    assert_eq!(vehicle_positions.len(), 1);

    assert_eq!(viewers[0], (1, DVec3::new(2500.0, 1000.0, 0.0), 90.0));

    assert_eq!(vehicle_positions[0], (1, DVec3::new(150.0, 200.0, 0.0)));

    assert_eq!(viewers.capacity(), viewer_capacity);
    assert_eq!(vehicle_positions.capacity(), vehicle_capacity);

    refresh_host_positions(
        std::iter::empty::<&omsi_net::Pose>(),
        &mut viewers,
        &mut vehicle_positions,
    );

    assert!(viewers.is_empty());
    assert!(vehicle_positions.is_empty());
    assert_eq!(viewers.capacity(), viewer_capacity);
    assert_eq!(vehicle_positions.capacity(), vehicle_capacity);
}
