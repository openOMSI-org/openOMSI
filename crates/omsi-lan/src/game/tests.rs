include!("../../../../tools/test-support/original_root.rs");
use super::*;

#[test]
fn multiplayer_hud_translates_client_states_and_preserves_session_details() {
    let mut lan = LanSession::join_addr(Vec::new(), None, "Driver", Default::default()).unwrap();
    let tr = |text: &str| match text {
        "Online: connecting ..." => "連線中...".into(),
        "Online: not connected: {reason} (chat /reconnect)" => {
            "未連線：{reason}（聊天 /reconnect）".into()
        }
        "Online: in {host}'s game, {others}" => "已加入 {host} 的遊戲，{others}".into(),
        "nobody else yet" => "尚無其他玩家".into(),
        "Online: {warning}" => "連線：{warning}".into(),
        "Map not installed" => "尚未安裝地圖".into(),
        _ => text.into(),
    };
    assert_eq!(hud_lines(&lan, &tr), ["連線中..."]);
    lan.rejected = Some("Map not installed".into());
    assert_eq!(
        hud_lines(&lan, &tr),
        ["未連線：尚未安裝地圖（聊天 /reconnect）"]
    );
    lan.rejected = None;
    lan.connected = true;
    lan.welcome = Some(omsi_net::Welcome {
        host_name: "Alice {others}".into(),
        session: 7,
        world: Default::default(),
        at: Instant::now(),
        players: 1,
    });
    lan.warnings.push("Map not installed".into());
    assert_eq!(
        hud_lines(&lan, &tr),
        [
            "已加入 Alice {others} 的遊戲，尚無其他玩家",
            "連線：尚未安裝地圖"
        ]
    );
}

#[test]
fn compatible_string_tables_check_picture_paths_at_the_local_index() {
    let table = crate::sync::VarTable {
        hash: 0,
        floats: Vec::new(),
        strings: vec![1, 0, u32::MAX],
    };
    let take = |values| mapped_remote_strings(&table, values, 2, &[1]).collect::<Vec<_>>();
    // A colon is valid in a display text but not in a picture path. The owner's
    // picture is wire slot 0; on this bus it is local slot 1.
    assert_eq!(
        take(vec![(0, "12:30".into()), (1, "12:30".into())]),
        vec![(0, "12:30".into())]
    );
    assert_eq!(
        take(vec![(0, r"..\Texture\blind.bmp".into())]),
        vec![(1, r"..\Texture\blind.bmp".into())]
    );
    for path in [r"\\host\share\x.bmp", "C:/x.bmp", "/dev/zero"] {
        assert!(take(vec![(0, path.into()), (1, path.into())]).is_empty());
    }
    assert!(take(vec![(2, "unmapped".into()), (3, "out of range".into())]).is_empty());
}

#[test]
fn runtime_weather_change_detects_custom_and_clearing_to_default() {
    let custom = "custom:vis=5000;br=0.80;wd=90;ws=4.0;t=22.0;rh=70;p=1013;c=2;cb=120;pt=1;pi=80;wet=0.50;snow=0;snowroad=0";
    assert!(runtime_weather_changed(
        custom,
        Some("Weather/#CAVOK.owt"),
        None
    ));
    assert!(!runtime_weather_changed(custom, Some(custom), None));
    assert!(!runtime_weather_changed(
        custom,
        Some(&custom.to_ascii_uppercase()),
        None
    ));
    assert!(!runtime_weather_changed(
        custom,
        Some("Weather/#CAVOK.owt"),
        Some(custom)
    ));
    // empty is a weather too: the host went back to the map's default
    assert!(runtime_weather_changed("", Some(custom), Some(custom)));
    assert!(!runtime_weather_changed("", None, Some(custom)));
}

/// The maps show another player with their bus, on foot where they walk, riding in a
/// third player's bus with that bus, and not at all riding in ours (#1011, #1080).
#[test]
fn the_maps_show_a_player_where_they_are() {
    let bus = (DVec3::new(100.0, 200.0, 5.0), 90.0);
    let third = |id: u32| (id == 7).then_some((DVec3::new(-50.0, 10.0, 0.0), 180.0));
    let mut pose = Pose {
        id: 3,
        ..Default::default()
    };
    let p = nav_player(&pose, " Anna ", bus, 2, false, third).unwrap();
    assert_eq!(
        (p.position, p.heading, p.name.as_str()),
        (bus.0, 90.0, "Anna")
    );
    pose.walker = Some(omsi_net::Walker {
        x: 1.0,
        y: 2.0,
        z: 3.0,
        heading: 45.0,
        ..Default::default()
    });
    let p = nav_player(&pose, "", bus, 2, false, third).unwrap();
    assert_eq!(
        (p.position, p.heading, p.name.as_str()),
        (DVec3::new(1.0, 2.0, 3.0), 45.0, "player 3")
    );
    pose.walker.as_mut().unwrap().aboard = Some(omsi_net::Aboard {
        owner: 7,
        ..Default::default()
    });
    assert_eq!(
        nav_player(&pose, "Anna", bus, 2, false, third)
            .unwrap()
            .position,
        DVec3::new(-50.0, 10.0, 0.0)
    );
    pose.walker.as_mut().unwrap().aboard = Some(omsi_net::Aboard {
        owner: 2,
        ..Default::default()
    });
    assert!(nav_player(&pose, "Anna", bus, 2, false, third).is_none());
}

pub(super) fn empty_type() -> omsi_sim::VehicleType {
    omsi_sim::VehicleType {
        def: Default::default(),
        model: Default::default(),
        model_dir: Default::default(),
        program: Arc::new(omsi_script::compile(&Default::default())),
        meshes: Vec::new(),
        lod_meshes: Vec::new(),
        paint_schemes: Vec::new(),
        texchanges: Vec::new(),
        wheel_meshes: Vec::new(),
        suspension_axles: Vec::new(),
        missing_packs: Vec::new(),
        mesh_bounds: Vec::new(),
        mesh_boxes: Vec::new(),
    }
}

/// A real, asset-free RemoteVehicle for testing the already-drawn player path.
pub(super) fn walker_remote(game: &mut LanGame, pose: &Pose) -> RemoteVehicle {
    let ty = Arc::new(omsi_sim::VehicleType {
        def: omsi_vehicle::Vehicle {
            axles: [-3.0, 3.0]
                .map(|long| omsi_vehicle::Axle {
                    long,
                    ..Default::default()
                })
                .to_vec(),
            ..Default::default()
        },
        ..empty_type()
    });
    let vehicle =
        omsi_sim::VehicleInstance::new(ty, omsi_sim::host::VehicleHost::new(Default::default()));
    let table = sync_table(game, &vehicle);
    let animations = animation_sync::Animations::new(table.animations.clone());
    RemoteVehicle {
        vehicle,
        name: pose.name.clone(),
        table,
        target: (DVec3::ZERO, 0.0),
        rear: Vec::new(),
        pose_seen: (DVec3::ZERO, Instant::now()),
        doors: Vec::new(),
        suspension: Vec::new(),
        values: Vec::new(),
        odometer: 0.0,
        horn: false,
        hof: None,
        shown: Default::default(),
        stand_in: false,
        fallback: false,
        read_failed: None,
        made_gen: 0,
        made_known: Default::default(),
        made_reading: None,
        last: pose.clone(),
        made_as: (pose.bus.clone(), pose.paint.clone(), pose.content.clone()),
        track: Default::default(),
        vars: None,
        local_schema: None,
        remote_schema: None,
        said_schema: Default::default(),
        synced: Default::default(),
        synced_strings: Default::default(),
        cars: Default::default(),
        car_synced: Default::default(),
        car_synced_strings: Default::default(),
        animations,
        animation_time: None,
        texture_subscription: None,
        script_wait: (0, 0.0),
        string_names: None,
    }
}

/// A client without a RemoteVehicle must still be drawn and mapped from its live
/// walker pose, even after dropping its bus. A heartbeat is not a walker.
#[test]
fn busless_walkers_survive_vehicle_changes_and_leave_with_the_peer() {
    let world = omsi_net::WorldInfo::default();
    let mut host = LanSession::host(0, "host", world.clone(), true).unwrap();
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], host.local_addr().unwrap().port()));
    let mut driver = LanSession::join_addr(vec![addr], None, "driver", world.clone()).unwrap();
    let mut viewer = LanSession::join_addr(vec![addr], None, "viewer", world).unwrap();
    let mut game = LanGame::default();
    let bus = Pose {
        bus: "Vehicles/test.bus".into(),
        flags: omsi_net::FLAG_VEHICLE,
        ..Default::default()
    };
    let foot = Pose {
        walker: Some(omsi_net::Walker {
            x: 12.0,
            y: 34.0,
            z: 5.0,
            heading: 90.0,
            ..Default::default()
        }),
        ..Default::default()
    };
    let beside_bus = Pose {
        walker: foot.walker,
        ..bus.clone()
    };
    for pose in [
        &foot,
        &bus,
        &beside_bus,
        &foot,
        &bus,
        &Pose::default(),
        &foot,
    ] {
        let expected = pose.walker;
        for _ in 0..200 {
            host.tick(0.05, &Pose::default());
            driver.tick(0.05, pose);
            viewer.tick(0.05, &Pose::default());
            if viewer.peers().any(|p| {
                p.has_pose
                    && p.has_info
                    && p.pose.id == driver.my_id
                    && p.pose.walker.is_some() == expected.is_some()
                    && p.pose.bus == pose.bus
                    && p.pose.has_vehicle() == pose.has_vehicle()
            }) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(viewer.peers().any(|p| {
            p.has_pose
                && p.has_info
                && p.pose.id == driver.my_id
                && p.pose.walker.is_some() == expected.is_some()
                && p.pose.bus == pose.bus
                && p.pose.has_vehicle() == pose.has_vehicle()
        }));
        assert_eq!(
            walkers_without_remote(&game, &viewer).count(),
            usize::from(expected.is_some())
        );
        let mapped = nav_players(&game, &viewer);
        if expected.is_some() {
            assert_eq!(mapped.len(), 1);
            assert_eq!(mapped[0].name, "driver");
            assert!(!mapped[0].friend);
            let seat = driver.friend_seat(driver.my_id).unwrap();
            assert_eq!(host.friend_seat(driver.my_id).as_ref(), Some(&seat));
            assert!(friends::among(&["0".repeat(32)], &viewer).is_empty());
            game.friends = friends::among(&[seat], &viewer);
            assert_eq!(game.friends.len(), 1);
            assert!(nav_players(&game, &viewer)[0].friend);
            game.friends.clear();
            assert!((mapped[0].position - DVec3::new(12.0, 34.0, 5.0)).length() < 0.01);
            if pose.has_vehicle() {
                // The peer still owns a bus, and its RemoteVehicle is drawn.
                let peer = viewer.peers().find(|p| p.pose.id == driver.my_id).unwrap();
                let remote = walker_remote(&mut game, &peer.pose);
                game.remotes.insert(driver.my_id, remote);
                assert_eq!(walkers_without_remote(&game, &viewer).count(), 0);
                assert_eq!(nav_players(&game, &viewer), mapped);
                game.remotes.remove(&driver.my_id);
            }
        } else {
            assert!(mapped.is_empty());
        }
    }
    drop(driver);
    for _ in 0..200 {
        host.tick(0.05, &Pose::default());
        viewer.tick(0.05, &Pose::default());
        if viewer.peers().all(|p| p.pose.name != "driver") {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(viewer.peers().all(|p| p.pose.name != "driver"));
    assert_eq!(walkers_without_remote(&game, &viewer).count(), 0);
    assert!(nav_players(&game, &viewer).is_empty());
}

/// What is seen comes before what is heard in the capped values list: the AA-FR Agora
/// L's sound variables filled it in name order before its roller blind's scroll.
#[test]
#[ignore = "needs OMSI_ROOT with AA-FR_BusBundle (not part of the stock install)"]
fn the_roller_blind_scroll_is_in_the_sync_table() {
    let root = original_root();
    let bus = root.join("Vehicles/AA-FR_BusBundle/2002_Agora_L_4d_main.bus");
    require_content(&[&bus]);
    let ty = omsi_sim::VehicleType::load(&root, &bus).expect("Agora L");
    let t = SyncTable::new(&ty, &[]);
    assert!(t.values.len() <= omsi_net::wire::MAX_VALUES);
    for want in ["Rollband_Linie_Trans", "Rollband_Linie_Trans_2"] {
        assert!(
            t.values.iter().any(|v| v.0.eq_ignore_ascii_case(want)),
            "no {want}: {}",
            t.describe()
        );
    }
}

/// An articulated bus's rear section is in its sync table: its lamps, displays' switches
/// and outside sounds (the AA-FR Agora L's rear section stood dark and silent in the
/// other players' games).
#[test]
#[ignore = "needs OMSI_ROOT with AA-FR_BusBundle (not part of the stock install)"]
fn the_rear_section_is_in_the_sync_table() {
    let root = original_root();
    let bus = root.join("Vehicles/AA-FR_BusBundle/2002_Agora_L_3d_main.bus");
    let trail = root.join("Vehicles/AA-FR_BusBundle/2002_Agora_L_3d_trail.bus");
    require_content(&[&bus, &trail]);
    let ty = omsi_sim::VehicleType::load(&root, &bus).expect("Agora L");
    let part = Arc::new(omsi_sim::VehicleType::load(&root, &trail).expect("Agora L trail"));
    let alone = SyncTable::new(&ty, &[]);
    let whole = SyncTable::new(&ty, &[part]);
    let count = |t: &SyncTable| t.lamps.len() + t.switches.len();
    assert!(
        count(&whole) > count(&alone),
        "alone {}, whole {}",
        alone.describe(),
        whole.describe()
    );
    assert!(
        !whole.part_sounds.is_empty(),
        "no sounds for the rear section: {}",
        whole.describe()
    );
    assert_ne!(whole.hash, alone.hash);
}

#[test]
fn admin_password_command_is_private_for_any_case() {
    assert_eq!(admin_chat_arg("/admin hunter2"), Some("hunter2"));
    assert_eq!(admin_chat_arg("/Admin hunter2"), Some("hunter2"));
    assert_eq!(admin_chat_arg(" /ADMIN    hunter2 "), Some("hunter2"));
    assert_eq!(admin_chat_arg("/aDmIn\thunter2"), Some("hunter2"));
    assert_eq!(admin_chat_arg("/admin"), Some(""));
    assert_eq!(admin_chat_arg("/administrator public"), None);
    assert_eq!(admin_chat_arg("/reconnect"), None);
}

/// (#2536) A line typed into the chat: the session's own commands, a `/`-line for the plugins,
/// or something to say - and a `/`-line is never mistaken for one of the others.
#[test]
fn a_slash_line_is_a_command_and_not_chat() {
    assert_eq!(
        chat_line("/login driver hunter2"),
        ChatLine::Command("/login driver hunter2".into())
    );
    assert_eq!(
        chat_line("/duty 12 A  "),
        ChatLine::Command("/duty 12 A".into()),
        "trimmed at the end"
    );
    // only a line that starts with the slash and a letter or digit right after it
    for said in ["  /duty 12 A", "/ hello", "//", "/)", "and/or"] {
        assert_eq!(
            chat_line(said),
            ChatLine::Say(said.trim().into()),
            "{said:?} is said"
        );
    }
    assert_eq!(
        chat_line("hello there"),
        ChatLine::Say("hello there".into())
    );
    assert_eq!(
        chat_line("/"),
        ChatLine::Say("/".into()),
        "a lone slash is just a slash, as it always was"
    );
    // the session's own lines keep their meaning, whatever the case they are typed in
    assert_eq!(chat_line("/admin pw"), ChatLine::Admin("pw".into()));
    assert_eq!(chat_line("/ADMIN pw"), ChatLine::Admin("pw".into()));
    assert_eq!(
        chat_line("/admin"),
        ChatLine::Admin(String::new()),
        "no password: the usage line"
    );
    assert_eq!(chat_line("/Reconnect"), ChatLine::Reconnect);
    assert_eq!(
        chat_line("/administrator"),
        ChatLine::Command("/administrator".into()),
        "not /admin"
    );
}

#[test]
fn slash_commands_stay_private_when_no_listener_is_available() {
    let mut lan = LanSession::join_addr(Vec::new(), None, "Driver", Default::default()).unwrap();
    let mut game = LanGame::default();
    game.take_commands = false;
    chat_send(&mut lan, &mut game, "/login driver hunter2");
    assert_eq!(game.plugin_commands.len(), 0);
    assert_eq!(
        game.chat.lines.last(),
        Some(&"* no plugin is listening for commands".to_string())
    );

    game.take_commands = true;
    chat_send(&mut lan, &mut game, "/login driver hunter2");
    assert_eq!(game.plugin_commands, vec!["/login driver hunter2"]);
    assert_eq!(
        game.chat.lines.last(),
        Some(&"* sent to the plugins".to_string())
    );

    // Unloading the last listener resets take_commands:
    game.take_commands = false;
    chat_send(&mut lan, &mut game, "/login driver hunter2");
    assert_eq!(game.plugin_commands.len(), 1);
    assert_eq!(
        game.chat.lines.last(),
        Some(&"* no plugin is listening for commands".to_string())
    );
}

#[test]
fn slash_command_queue_limit_reports_error_and_drops_excess() {
    let mut lan = LanSession::join_addr(Vec::new(), None, "Driver", Default::default()).unwrap();
    let mut game = LanGame::default();
    game.take_commands = true;

    for i in 0..32 {
        chat_send(&mut lan, &mut game, &format!("/cmd {i}"));
        assert_eq!(
            game.chat.lines.last(),
            Some(&"* sent to the plugins".to_string())
        );
    }
    assert_eq!(game.plugin_commands.len(), 32);

    // 33rd command exceeds the queue limit of 32:
    chat_send(&mut lan, &mut game, "/cmd 32");
    assert_eq!(game.plugin_commands.len(), 32);
    assert_eq!(
        game.chat.lines.last(),
        Some(&"* plugin command queue is full".to_string())
    );
}

#[test]
fn a_dedicated_server_runs_a_players_bus_scripts_every_fourth_step_with_their_time() {
    let mut wait = (0, 0.0);
    // a game: every step, with that step's time
    assert_eq!(scripts_due(&mut wait, 0.016, 1), Some(0.016));
    assert_eq!(wait, (0, 0.0));
    // a server: once every SERVER_SCRIPT_EVERY steps, with the time of all of them
    let dt = 1.0 / 60.0;
    let server = script_every(true, Some(10.0), true, false, true);
    assert_eq!(server, SERVER_SCRIPT_EVERY);
    let ran: Vec<Option<f32>> = (0..8).map(|_| scripts_due(&mut wait, dt, server)).collect();
    let every = SERVER_SCRIPT_EVERY as usize;
    for (i, r) in ran.iter().enumerate() {
        if (i + 1) % every == 0 {
            let t = r.expect("due");
            assert!((t - dt * every as f32).abs() < 1e-6, "{t}");
        } else {
            assert_eq!(*r, None, "step {i}");
        }
    }
}

/// In a game, another player's bus runs its scripts every frame close by, every 4 frames
/// out to 500 m and every 12 beyond, twice as far apart with the game struggling; the bus we
/// ride in, a game with no camera and `OMSI_REMOTE_SCRIPTS_FULL` run them every frame.
#[test]
fn a_players_bus_far_from_the_camera_runs_its_scripts_less_often() {
    let every = |d: f64, struggling| script_every(false, Some(d), false, struggling, false);
    assert_eq!(every(0.0, false), 1);
    assert_eq!(every(REMOTE_SCRIPTS_NEAR, false), 1);
    assert_eq!(every(REMOTE_SCRIPTS_NEAR, true), 1);
    assert_eq!(every(121.0, false), 4);
    assert_eq!(every(REMOTE_SCRIPTS_MID, false), 4);
    assert_eq!(every(501.0, false), 12);
    assert_eq!(every(5000.0, false), 12);
    assert_eq!(every(300.0, true), 8);
    assert_eq!(every(5000.0, true), 24);
    // the bus we ride in, never
    assert_eq!(script_every(false, Some(5000.0), true, true, false), 1);
    // no camera (an offscreen game), or the scripts asked for in full
    assert_eq!(script_every(false, None, false, true, false), 1);
    assert_eq!(script_every(false, Some(5000.0), false, true, true), 1);
}

/// A bus whose scripts wait runs them with all the time that passed meanwhile, also when it
/// comes close and runs every frame again.
#[test]
fn scripts_that_wait_run_with_the_time_that_passed() {
    let dt = 1.0 / 60.0;
    let mut wait = (0, 0.0);
    let mut ran = 0.0;
    for _ in 0..24 {
        ran += scripts_due(&mut wait, dt, 12).unwrap_or(0.0);
    }
    assert!((ran - 24.0 * dt).abs() < 1e-5, "{ran}");
    assert_eq!(wait, (0, 0.0));
    // five frames waited far away; the sixth, close by, runs with all six
    for _ in 0..5 {
        assert_eq!(scripts_due(&mut wait, dt, 12), None);
    }
    let t = scripts_due(&mut wait, dt, 1).expect("close by: every frame");
    assert!((t - 6.0 * dt).abs() < 1e-6, "{t}");
    assert_eq!(scripts_due(&mut wait, dt, 1), Some(dt));
}

/// A remote bus's display variables are worked out once and kept: the same names as working
/// them out anew, the second time without looking at the bus again.
#[test]
fn a_remote_bus_keeps_its_display_variables_once_worked_out() {
    let mut game = LanGame::default();
    let mut rv = walker_remote(&mut game, &Pose::default());
    let mut ty = (*rv.vehicle.ty).clone();
    ty.model.text_textures = ["Line", "line", "Destination"]
        .map(|v| omsi_model::TextTexture {
            variable: v.into(),
            ..Default::default()
        })
        .to_vec();
    rv.vehicle.ty = Arc::new(ty);
    let fresh = (display_vars(&rv.vehicle), freetex_names(&rv.vehicle.ty));
    assert_eq!(fresh.0, ["Line", "Destination"]);
    let first = {
        let (d, f) = string_names(&mut rv.string_names, &rv.vehicle);
        (d.to_vec(), f.to_vec())
    };
    assert_eq!(first, fresh);
    let kept = rv.string_names.as_ref().map(|n| n.0.as_ptr());
    let (d, _) = string_names(&mut rv.string_names, &rv.vehicle);
    assert_eq!(Some(d.as_ptr()), kept, "the second time is the kept list");
}
