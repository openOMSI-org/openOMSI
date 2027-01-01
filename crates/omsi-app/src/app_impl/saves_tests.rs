use super::{NAME_MAX, autosave_due, newer_quicksave, slot_target};
use crate::game_lists::ListKind;
use crate::settings::Settings;
use omsi_launcher_lib::SavedSituation;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};
use winit::keyboard::KeyCode;

fn app() -> crate::App {
    crate::assemble_app(
        <crate::cli::Args as clap::Parser>::parse_from(["openomsi"]),
        crate::settings::Settings::default(),
    )
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("openomsi-saves-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn touch(file: &PathBuf) {
    std::fs::write(file, "[name]\n").unwrap();
}

fn slot(file: PathBuf, name: &str, chosen: bool) -> SavedSituation {
    SavedSituation {
        file,
        name: name.into(),
        saved: 0,
        slot: true,
        editable: true,
        chosen,
    }
}

fn first_action(app: &crate::App) -> String {
    app.menus.admin_list.as_ref().unwrap()[0].1.clone()
}

fn keyboard_on() -> bool {
    crate::platform::TEXT_INPUT_ON.with(|t| t.get())
}

#[test]
fn a_typed_name_is_edited_and_escape_cancels_it() {
    let mut app = app();
    app.open_list(ListKind::SaveSlots);
    assert_eq!(first_action(&app), "named");

    app.chooser_pick(0);
    assert_eq!(app.menus.list_kind, Some(ListKind::SaveSlots));
    assert_eq!(app.menus.menu_edit.as_deref(), Some(""));
    assert!(keyboard_on());

    app.route_edit_text("Night run!");
    app.chooser_key(KeyCode::Backspace);
    assert_eq!(app.menus.menu_edit.as_deref(), Some("Night run"));
    assert!(
        app.menus.admin_list.as_ref().unwrap()[0]
            .0
            .contains("Night run_")
    );

    app.route_edit_text(&"x".repeat(2 * NAME_MAX));
    assert_eq!(
        app.menus.menu_edit.as_ref().unwrap().chars().count(),
        NAME_MAX
    );

    app.chooser_key(KeyCode::Escape);
    assert_eq!(app.menus.menu_edit, None);
    assert!(!keyboard_on());
    assert_eq!(app.menus.list_kind, Some(ListKind::SaveSlots));
    assert_eq!(first_action(&app), "named");
    assert!(app.service_msg.is_none());
}

#[test]
fn enter_ignores_a_blank_name_and_closes_the_menu_on_a_typed_one() {
    let mut app = app();
    app.menus.game_menu = Some(0);
    app.open_list(ListKind::SaveSlots);
    app.chooser_pick(0);
    app.route_edit_text("   ");
    app.chooser_key(KeyCode::Enter);
    assert_eq!(app.menus.menu_edit, None);
    assert_eq!(app.menus.list_kind, Some(ListKind::SaveSlots));
    assert_eq!(app.menus.game_menu, Some(0));

    app.chooser_pick(0);
    app.route_edit_text("Night run");
    app.chooser_key(KeyCode::NumpadEnter);
    assert_eq!(app.menus.menu_edit, None);
    assert!(!keyboard_on());
    assert_eq!(app.menus.game_menu, None);
}

#[test]
fn a_new_slot_takes_the_first_number_free_in_both_folders() {
    let dir = temp("new");
    let fallback = temp("new-fallback");
    touch(&dir.join("Slot 1.osn"));
    touch(&fallback.join("Slot 2.osn"));

    let (n, out, named) = slot_target(&dir, Some(fallback.as_path()), None, None).unwrap();
    assert_eq!(
        (n.as_str(), out, named),
        ("3", dir.join("Slot 3.osn"), None)
    );

    let (_, _, named) = slot_target(
        &dir,
        Some(fallback.as_path()),
        None,
        Some("  Night\u{7} run \n".into()),
    )
    .unwrap();
    assert_eq!(named.as_deref(), Some("Night run"));

    let (_, _, named) = slot_target(&dir, None, None, Some("y".repeat(2 * NAME_MAX))).unwrap();
    assert_eq!(named.unwrap().chars().count(), NAME_MAX);

    let (n, _, named) = slot_target(&dir, None, None, Some("   ".into())).unwrap();
    assert_eq!((n.as_str(), named), ("2", None));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&fallback);
}

#[test]
fn saving_over_a_slot_keeps_its_file_number_and_chosen_name() {
    let dir = temp("over");
    let third = dir.join("Slot 3.osn");
    touch(&third);

    let kept = slot_target(
        &dir,
        None,
        Some(slot(third.clone(), "Depot run", true)),
        None,
    );
    assert_eq!(
        kept,
        Some(("3".into(), third.clone(), Some("Depot run".into())))
    );

    let auto = slot_target(
        &dir,
        None,
        Some(slot(third.clone(), "Slot 3: bus, 08:00", false)),
        None,
    );
    assert_eq!(auto, Some(("3".into(), third.clone(), None)));

    let renamed = slot_target(
        &dir,
        None,
        Some(slot(third.clone(), "Depot run", true)),
        Some("Evening".into()),
    );
    assert_eq!(renamed, Some(("3".into(), third, Some("Evening".into()))));

    let evening = dir.join("Evening.osn");
    let (n, out, _) = slot_target(
        &dir,
        None,
        Some(slot(evening.clone(), "Evening", true)),
        None,
    )
    .unwrap();
    assert_eq!((n.as_str(), out), ("Evening", evening));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_newer_quicksave_of_the_two_folders_is_loaded() {
    let dir = temp("quick");
    let main = dir.join("main.osn");
    let fallback = dir.join("fallback.osn");
    assert_eq!(newer_quicksave(main.clone(), Some(fallback.clone())), None);

    touch(&main);
    assert_eq!(
        newer_quicksave(main.clone(), Some(fallback.clone())),
        Some(main.clone())
    );
    assert_eq!(newer_quicksave(main.clone(), None), Some(main.clone()));

    touch(&fallback);
    let later = SystemTime::now() + Duration::from_secs(60);
    std::fs::File::options()
        .write(true)
        .open(&fallback)
        .unwrap()
        .set_modified(later)
        .unwrap();
    assert_eq!(
        newer_quicksave(main.clone(), Some(fallback.clone())),
        Some(fallback.clone())
    );

    std::fs::remove_file(&main).unwrap();
    assert_eq!(
        newer_quicksave(main, Some(fallback.clone())),
        Some(fallback)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_row_of_load_a_situation_asks_for_its_file() {
    let quick = PathBuf::from("Situations/quicksave.osn");
    let depot = PathBuf::from("maps/Grundorf/Saves/Slot 1.osn");
    let rows = crate::game_lists::load_rows(
        Some(quick.clone()),
        vec![slot(depot.clone(), "Depot run", true)],
    );
    let actions: Vec<&str> = rows.iter().map(|r| r.1.as_str()).collect();
    assert_eq!(
        actions,
        [
            format!("load {}", quick.to_string_lossy()),
            format!("load {}", depot.to_string_lossy())
        ]
    );
    assert_eq!(rows[1].0, "Depot run");

    let mut app = app();
    app.menus.game_menu = Some(0);
    app.menus.list_kind = Some(ListKind::LoadSaves);
    app.menus.admin_list = Some(rows);
    app.menus.chooser = Some(1);
    app.chooser_pick(1);
    assert_eq!(app.menus.load_request, Some(depot));
    assert_eq!(app.menus.game_menu, None);

    let empty = crate::game_lists::load_rows(None, Vec::new());
    assert_eq!(empty.len(), 1);
    assert_eq!(empty[0].1, "back");
    let mut app = self::app();
    app.menus.list_kind = Some(ListKind::LoadSaves);
    app.menus.admin_list = Some(empty);
    app.chooser_pick(0);
    assert_eq!(app.menus.load_request, None);
}

#[test]
fn the_plugin_load_command_loads_the_quicksave_or_says_there_is_none() {
    let quick = PathBuf::from("Situations/quicksave.osn");
    let mut app = app();
    app.integrations.plugin_command = true;
    app.menus.game_menu = Some(0);
    app.choose_load(Some(quick.clone()));
    assert_eq!(app.menus.load_request, Some(quick));
    assert_eq!(app.menus.game_menu, None);
    assert!(app.service_msg.is_none());

    let mut app = self::app();
    app.integrations.plugin_command = true;
    app.choose_load(None);
    assert_eq!(app.menus.load_request, None);
    assert!(
        app.service_msg
            .as_ref()
            .is_some_and(|m| m.0.starts_with("No quicksave yet"))
    );

    let mut app = self::app();
    app.choose_load(None);
    assert_eq!(app.menus.list_kind, Some(ListKind::LoadSaves));
    assert_eq!(app.menus.load_request, None);
}

#[test]
fn an_autosave_is_due_as_often_as_the_setting_says() {
    for (setting, seconds) in [("1", 60.0), ("3", 180.0), ("5", 300.0), ("10", 600.0)] {
        for stopped in [false, true] {
            assert!(!autosave_due(setting, seconds - 0.1, stopped), "{setting}");
            assert!(autosave_due(setting, seconds, stopped), "{setting}");
        }
    }
    assert!(!autosave_due("off", 1e6, true));
    assert!(!autosave_due("stop", 1e6, false));
    assert!(!autosave_due("stop", 59.0, true));
    assert!(autosave_due("stop", 60.0, true));
}

#[test]
fn autosave_setting_round_trips_through_game_and_launcher() {
    assert_eq!(Settings::default().autosave, "5");
    for (written, kept) in [
        ("off", "off"),
        ("0", "off"),
        ("1", "1"),
        ("3", "3"),
        ("5", "5"),
        ("10", "10"),
        ("STOP", "stop"),
        ("often", "5"),
    ] {
        let s = Settings::from_text(&format!("autosave={written}\n"));
        assert_eq!(s.autosave, kept);
        let launcher = omsi_launcher_lib::settings_from_text(Some(&s.to_text()));
        assert_eq!(launcher["autosave"], kept);
        let saved = omsi_launcher_lib::settings_to_text(&launcher, None);
        assert_eq!(Settings::from_text(&saved).autosave, kept);
    }
}

/// Runs the test `name` in a process of its own (the settings folder is the environment's):
/// true in that process.
fn in_its_own_process(name: &str) -> bool {
    if std::env::var_os("OPENOMSI_TEST_OWN_PROCESS").is_some() {
        return true;
    }
    let dir = temp(name);
    let done = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "--nocapture"])
        .arg(format!("app_impl::saves::tests::{name}"))
        .env("OPENOMSI_TEST_OWN_PROCESS", "1")
        .env("OMSI_USER_DIR", &dir)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let said = String::from_utf8_lossy(&done.stdout);
    assert!(done.status.success() && said.contains("1 passed"), "{said}");
    false
}

#[test]
fn a_session_that_ends_without_a_bus_is_written_and_nothing_twice() {
    if !in_its_own_process("a_session_that_ends_without_a_bus_is_written_and_nothing_twice") {
        return;
    }
    use omsi_launcher_lib::depot;
    let dir = PathBuf::from(std::env::var_os("OMSI_USER_DIR").unwrap());
    let bus = |id: &str| depot::DepotBus {
        id: id.into(),
        ..Default::default()
    };
    depot::save(&depot::Depot {
        buses: vec![bus("mine")],
        ..Default::default()
    })
    .unwrap();
    let mine = || depot::load().unwrap().buses[0].clone();
    let file = dir.join("me.odr");
    let hektom = || omsi_content::Driver::load(&file).unwrap().hektom;

    let mut app = app();
    app.args.depot = Some("mine".into());
    app.player = Some(crate::spawn::cabin_input_tests::player());
    app.session.career.path = Some(file.clone());
    (app.session.career.seconds, app.session.career.metres) = (60.0, 3000.0);
    app.release_player();
    assert_eq!((mine().metres, mine().sessions), (3000.0, 1));
    assert_eq!(app.args.depot, None, "another bus is not taken for it");

    // (taken back, driven on, and given away again before the game is closed)
    app.player = Some(crate::spawn::cabin_input_tests::player());
    app.args.depot = Some("mine".into());
    (app.session.career.seconds, app.session.career.metres) = (90.0, 5000.0);
    app.release_player();
    assert_eq!((mine().metres, mine().sessions), (5000.0, 2));

    app.finish_session();
    app.finish_session();
    assert_eq!(hektom(), 50.0);
    assert_eq!((mine().metres, mine().sessions), (5000.0, 2));
    assert_eq!(std::fs::read_dir(dir.join("sessions")).unwrap().count(), 1);

    // (two buses of one model, driven one after the other: each keeps its own kilometres)
    depot::save(&depot::Depot {
        buses: vec![bus("first"), bus("second")],
        ..Default::default()
    })
    .unwrap();
    let metres = || {
        depot::load()
            .unwrap()
            .buses
            .iter()
            .map(|b| b.metres)
            .collect::<Vec<_>>()
    };
    let [first, second] = [(); 2].map(|_| crate::spawn::cabin_input_tests::player());
    app.args.depot = Some("first".into());
    app.session
        .depot_ids
        .standing
        .push((second.uid, "second".into()));
    app.player = Some(first);
    app.session.placed = vec![second];
    app.follow_depot_bus();
    app.session.depot_base = crate::depot_bus::base_now(&app.session.career);
    for (driven, kilometres) in [("second", [1000.0, 0.0]), ("first", [1000.0, 2000.0])] {
        app.session.career.metres += if driven == "second" { 1000.0 } else { 2000.0 };
        app.session.career.seconds += 60.0;
        let left = app.player.replace(app.session.placed.remove(0)).unwrap();
        app.session.placed.push(left);
        app.follow_depot_bus();
        assert_eq!(app.args.depot.as_deref(), Some(driven));
        assert_eq!(metres(), kilometres);
    }

    // (on the depot's own map: none is parked twice, and a saved session leaves them out)
    let missing = |app: &mut crate::App| {
        (app.depot_buses_missing().into_iter())
            .map(|b| b.0.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        missing(&mut app),
        [""; 0],
        "one is driven, one stands there"
    );
    assert_eq!(app.placed_but_standing(true).len(), 0);
    assert_eq!(app.placed_but_standing(false).len(), 1);
    // (removed from the world, or with an AI whose car is gone: in the depot again)
    app.session.placed.clear();
    app.session.depot_ids.given.push((99, "second".into()));
    app.follow_depot_bus();
    assert_eq!(missing(&mut app), ["second"]);
    app.player = None;
    assert_eq!(missing(&mut app).len(), 2);
}

/// All the buses here are of one model: only their depot ids tell them apart.
#[test]
fn a_depot_id_never_goes_to_another_vehicle() {
    if !in_its_own_process("a_depot_id_never_goes_to_another_vehicle") {
        return;
    }
    use crate::spawn::cabin_input_tests::player;
    use omsi_launcher_lib::depot;
    let file = player().vehicle.ty.def.path.to_string_lossy().into_owned();
    let bus = |id: &str| depot::DepotBus {
        id: id.into(),
        bus: file.clone(),
        ..Default::default()
    };
    depot::save(&depot::Depot {
        buses: vec![bus("first"), bus("second")],
        ..Default::default()
    })
    .unwrap();
    let km = || {
        let buses = depot::load().unwrap().buses;
        [buses[0].metres / 1000.0, buses[1].metres / 1000.0]
    };
    fn drive(app: &mut crate::App, km: f64) {
        app.session.career.metres += km * 1000.0;
        app.session.career.seconds += 60.0;
    }
    let second = || Some(("second".to_string(), file.clone()));

    let mut app = app();
    app.args.depot = Some("first".into());
    app.player = Some(player());
    app.follow_depot_bus();
    drive(&mut app, 1.0);

    // The second is asked for, and its loading fails.
    app.begin_depot_switch(true);
    app.session.depot_prev.as_mut().unwrap().next = second();
    drive(&mut app, 1.0);
    app.settle_depot_switch(false);
    assert_eq!(app.args.depot.as_deref(), Some("first"));
    // (an order of the shifts page: the company is told the wear from there)
    crate::app_impl::company_shifts::run(&mut app, "bus");
    assert_eq!(km(), [2.0, 0.0]);

    // One that was to be parked fails: the vehicle placed last is not taken for it.
    app.session.depot_ids.parking = Some("second".into());
    app.session.placed.push(player());
    app.follow_depot_bus();
    assert_eq!(app.session.depot_ids.here().count(), 0);

    // An unrelated bus takes the driven one's place, then a depot bus takes its place.
    let base = |app: &crate::App| crate::depot_bus::base_now(&app.session.career);
    app.session.depot_base = base(&app);
    for (next, id) in [(None, None), (second(), Some("second"))] {
        drive(&mut app, 1.0);
        app.begin_depot_switch(true);
        app.session.depot_prev.as_mut().unwrap().next = next;
        // (driven on while the new one loads)
        drive(&mut app, 1.0);
        let new = player();
        app.menus.swapped.uid = Some(new.uid);
        app.menus.swapped.out = vec![("engine_wear".into(), 7.0)];
        app.player = Some(new);
        app.settle_depot_switch(false);
        app.follow_depot_bus();
        assert_eq!(app.args.depot.as_deref(), id);
        assert_eq!(km(), [4.0, 0.0]);
        let buses = depot::load().unwrap().buses;
        assert_eq!(buses[0].wear, [("engine_wear".to_string(), 7.0)]);
        assert!(buses[1].wear.is_empty());
    }

    // The depot bus is left standing, or removed, and an unrelated one driven.
    drive(&mut app, 1.0);
    let left = app.player.replace(player()).unwrap();
    app.session.placed = vec![left];
    app.follow_depot_bus();
    assert_eq!((app.args.depot.as_deref(), km()), (None, [4.0, 1.0]));
    drive(&mut app, 1.0);
    let other = app.player.replace(app.session.placed.remove(0)).unwrap();
    app.session.placed.push(other);
    app.follow_depot_bus();
    assert_eq!(app.args.depot.as_deref(), Some("second"));
    app.release_player();
    app.player = app.session.placed.pop();
    app.follow_depot_bus();
    drive(&mut app, 1.0);
    app.record_depot_bus();
    assert_eq!((app.args.depot.as_deref(), km()), (None, [4.0, 1.0]));

    // The AI drives the first, the player an unrelated one, then the first again.
    app.release_player();
    app.player = Some(player());
    app.follow_depot_bus();
    drive(&mut app, 1.0);
    let ids = &mut app.session.depot_ids;
    ids.given = vec![(98, "second".into()), (99, "first".into())];
    let back = player();
    ids.taken_back(99, back.uid);
    let other = app.player.replace(back).unwrap();
    app.session.placed.push(other);
    app.follow_depot_bus();
    assert_eq!(
        (app.args.depot.as_deref(), km()),
        (Some("first"), [4.0, 1.0])
    );
    drive(&mut app, 1.0);
    app.release_player();
    assert_eq!(km(), [5.0, 1.0]);
}

#[test]
fn a_company_bus_keeps_its_wear_without_an_end_of_the_drive() {
    if !in_its_own_process("a_company_bus_keeps_its_wear_without_an_end_of_the_drive") {
        return;
    }
    use crate::spawn::cabin_input_tests::player;
    use omsi_launcher_lib::depot;
    let lent = format!("{}-duty7", "0a".repeat(16));
    let bus = |id: &str| depot::DepotBus {
        id: id.into(),
        bus: player().vehicle.ty.def.path.to_string_lossy().into_owned(),
        ..Default::default()
    };
    let buses = vec![bus("mine"), bus(&lent)];
    depot::save(&depot::Depot {
        buses,
        ..Default::default()
    })
    .unwrap();
    let mut app = app();
    for (id, kept) in [("mine", 0.0), (lent.as_str(), 2000.0)] {
        app.args.depot = Some(id.into());
        app.player = Some(player());
        app.session.depot_base = crate::depot_bus::base_now(&app.session.career);
        for seconds in [61.0, 5.0] {
            app.session.career.metres += 2000.0;
            app.session.career.seconds += seconds;
            app.keep_lent_bus();
        }
        app.session.depot_ids.kept();
        let d = depot::load().unwrap();
        let b = d.get(id).unwrap();
        assert_eq!((b.metres, b.wear.is_empty()), (kept, kept == 0.0), "{id}");
    }
}

#[test]
fn a_shift_from_the_depot_counts_from_its_gate() {
    if !in_its_own_process("a_shift_from_the_depot_counts_from_its_gate") {
        return;
    }
    use crate::app_impl::depot_leave::Leaving;
    use omsi_launcher_lib::depot;
    let dir = PathBuf::from(std::env::var_os("OMSI_USER_DIR").unwrap());
    let first = crate::spawn::cabin_input_tests::player();
    depot::save(&depot::Depot {
        buses: vec![depot::DepotBus {
            id: "first".into(),
            bus: first.vehicle.ty.def.path.to_string_lossy().into_owned(),
            ..Default::default()
        }],
        ..Default::default()
    })
    .unwrap();
    let mine = || {
        let b = depot::load().unwrap().buses.remove(0);
        (b.metres, b.sessions)
    };
    let mut app = app();
    app.args.shift = Some(r#"["--map","maps/Gone/global.cfg","--depot","first"]"#.into());
    app.args.depot = Some("first".into());
    app.args.paint = Some("the launcher's".into());
    app.player = Some(first);
    app.player.as_mut().unwrap().vehicle.host.paint_scheme = Some(Some(3));
    app.follow_depot_bus();
    app.session.autosave.at = 900.0;
    app.session.career.metres = 3000.0;
    app.session.career.seconds = 900.0;
    assert!(app.leave_for_the_shift());
    assert_eq!(mine(), (3000.0, 1));
    assert_eq!(std::fs::read_dir(dir.join("sessions")).unwrap().count(), 1);
    assert_eq!(app.session.autosave.at, 0.0);

    let Some(Leaving::Placing(job)) = app.session.depot_ids.leaving.take() else {
        panic!("the shift is not on its way");
    };
    app.args = job.join().unwrap();
    assert!(app.args.same_bus && app.args.is_resuming());
    assert!(app.args.shift.is_some() && !app.args.on_foot);
    assert_eq!(app.args.paint.as_deref(), Some("3"), "painted in the yard");

    let fresh =
        |a| crate::app_impl::vehicles::placement_args(a, "b".into(), "0,0,0".into(), None, None);
    assert!(app.args.dirt.is_some() && fresh(&app.args).dirt.is_none());
    let mut in_a_room = app.args.clone();
    crate::app_impl::rooms::forget_the_bus(&mut in_a_room);
    assert!(!in_a_room.is_resuming() && !in_a_room.same_bus && in_a_room.dirt.is_none());
    in_a_room.dirt = Some(0.5);
    crate::app_impl::rooms::forget_the_bus(&mut in_a_room);
    assert_eq!(
        fresh(&in_a_room).dirt,
        Some(0.5),
        "--dirt of the command line"
    );

    // (shorter than the yard: it counts whole all the same)
    app.player = Some(crate::spawn::cabin_input_tests::player());
    app.session.career.metres += 1000.0;
    app.session.career.seconds += 60.0;
    app.finish_session();
    assert_eq!(mine(), (4000.0, 2));
    assert_eq!(std::fs::read_dir(dir.join("sessions")).unwrap().count(), 2);
}

#[test]
fn a_save_knows_its_depot_bus_on_the_depots_map_only() {
    let root = temp("depot-bus");
    for (map, bays) in [
        ("yard", "[openomsi_bays]\n1\n0\n0\n0\n0\n12\n0\n"),
        ("town", ""),
    ] {
        let dir = root.join("maps").join(map);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("global.cfg"), format!("[name]\n{map}\n\n{bays}")).unwrap();
    }
    let load = |map: &str, saved: Option<&str>| {
        let mut args =
            <crate::cli::Args as clap::Parser>::parse_from(["openomsi", "--depot", "given"]);
        args.root = root.clone();
        crate::situation::apply_situation_parsed(
            &omsi_content::Situation {
                map: format!("maps\\{map}\\global.cfg"),
                vehicles: vec![omsi_content::situation::SituationVehicle {
                    is_my_vehicle: true,
                    depot: saved.map(Into::into),
                    ..Default::default()
                }],
                ..Default::default()
            },
            &mut args,
        );
        args.depot
    };
    assert_eq!(load("yard", Some("b7")).as_deref(), Some("b7"));
    assert_eq!(load("yard", None), None, "another bus");
    assert_eq!(load("town", Some("b7")).as_deref(), Some("given"));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_closed_game_is_no_crash_whatever_follows() {
    if !in_its_own_process("a_closed_game_is_no_crash_whatever_follows") {
        return;
    }
    omsi_platform::diagnostics::start(serde_json::json!({}));
    let end = || {
        let file = std::fs::read_dir(omsi_platform::diagnostics::dir()).unwrap();
        let file = file.flatten().next().unwrap().path();
        let record = std::fs::read(file).unwrap();
        serde_json::from_slice::<serde_json::Value>(&record).unwrap()["end"].clone()
    };
    let mut app = app();
    app.finish_session();
    assert_eq!(end(), "clean");
}
