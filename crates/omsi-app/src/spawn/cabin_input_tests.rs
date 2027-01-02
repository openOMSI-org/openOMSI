use super::*;

pub(crate) fn player() -> Player {
    // A bounded control, like an authored door with physical end stops.
    let mut vehicle = crate::schedule::tests::script_test_vehicle(
        "{trigger:knob_drag}\n(L.L.value) (L.S.mouse_y) 100 / + 0 max 1 min (S.L.value)\n{end}\n\
         {trigger:knob_off}\n(L.L.releases) 1 + (S.L.releases)\n{end}\n",
        "value\nreleases\n",
        "",
    );
    let ty = Arc::make_mut(&mut vehicle.ty);
    ty.model.meshes.push(omsi_model::MeshDef {
        mouse_event: Some("knob".into()),
        animations: vec![omsi_model::Animation {
            variable: "value".into(),
            ..Default::default()
        }],
        ..Default::default()
    });
    ty.meshes.push(omsi_sim::vehicle::VehicleMesh {
        def_index: 0,
        data: Default::default(),
        file: Default::default(),
        stamp: 0,
        materials: vec![],
        overrides: vec![],
        pivot: glam::Mat4::IDENTITY,
        viewpoint: 0,
        skin: vec![],
        keep_winding: false,
    });
    vehicle.mesh_props.resize_with(1, Default::default);
    vehicle.set_var("value", 0.4);
    let ty = vehicle.ty.clone();
    let render = scene::VehicleRender {
        window_wipers: None,
        instances: vec![],
        far: vec![],
        own_materials: vec![],
        set: None,
        variants: vec![],
        text_textures: vec![],
        script_textures: vec![],
        shared_script: false,
        displays_far: false,
        display_tick: 0,
        skinned: vec![],
        damaged: vec![],
        glass_cracks: vec![],
        broken_panes: vec![],
        breaking: vec![],
        damage_originals: vec![],
        scratch_layers: vec![],
        wheels: vec![],
        hidden: false,
        interior_lamps: Default::default(),
        interior_blocks: Default::default(),
        own_set: None,
        ..Default::default()
    };
    let mut player = new_player(vehicle, render, vec![], vec![], false, &ty);
    player.pressed_mesh = Some(0);
    player.press_info = (false, 0.0);
    player
}

#[test]
fn precise_release_retains_short_drag_and_fires_button_off_once() {
    let mut player = player();
    player.drag(0.0, 0.5);
    player.release_precise();
    assert!((player.vehicle.var("value").unwrap() - 0.405).abs() < 1e-6);
    assert_eq!(player.vehicle.var("releases"), Some(1.0));
    assert!(player.auto_drag.is_none());
    assert!(player.pressed_mesh.is_none());
    player.release_precise();
    assert_eq!(player.vehicle.var("releases"), Some(1.0));
}

#[test]
fn desktop_click_keeps_endpoint_fallback_and_precise_cancel_stops_it() {
    let mut player = player();
    player.release();
    assert!(player.auto_drag.is_some());
    player.vehicle.host.mouse = (0.0, 5.0);
    player.release_precise();
    assert!(player.auto_drag.is_none());
    assert_eq!(player.vehicle.host.mouse, (0.0, 0.0));
    assert_eq!(player.vehicle.var("releases"), Some(2.0));
}

#[test]
fn desktop_escape_finishes_pending_drag_and_keeps_endpoint_fallback() {
    use clap::Parser;
    let mut app = crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
    app.player = Some(player());
    app.input.dragging = true;
    app.input.drag_delta = (0.0, 0.5);
    app.input.buttons_held = (true, false);
    app.open_game_menu();
    let player = app.player.as_ref().unwrap();
    assert!(player.pressed_mesh.is_none());
    assert!(player.auto_drag.is_some());
    assert!((player.vehicle.var("value").unwrap() - 0.405).abs() < 1e-6);
    assert_eq!(player.vehicle.var("releases"), Some(1.0));
    assert!(!app.input.dragging);
    assert_eq!(app.input.drag_delta, (0.0, 0.0));
    assert_eq!(app.input.buttons_held, (false, false));
    app.close_game_menu();
    assert!(!app.input.dragging);
}

#[test]
fn a_click_or_a_tiny_turn_leaves_a_heating_knob_where_it_is() {
    for event in ["cp_heizregler_temp", "cp_klimator_sw", "ac_drv_fan"] {
        let mut p = player();
        let script = format!(
            "{{trigger:{event}_drag}}\n(L.L.value) (L.S.mouse_y) 100 / + 0 max 1 min (S.L.value)\n{{end}}\n"
        );
        let knob = crate::schedule::tests::script_test_vehicle(&script, "value\n", "");
        let ty = Arc::make_mut(&mut p.vehicle.ty);
        ty.program = knob.ty.program.clone();
        ty.model.meshes[0].mouse_event = Some(event.into());
        p.drag(0.0, 2.0);
        p.release();
        assert!(p.auto_drag.is_none(), "{event}");
        assert!(
            (p.vehicle.var("value").unwrap() - 0.42).abs() < 1e-6,
            "{event}"
        );
    }
}

fn automatically_moving_control() -> Player {
    let mut p = player();
    p.release();
    assert!(p.auto_drag.is_some());
    p
}

#[test]
fn desktop_escape_preserves_an_auto_drag_until_it_finishes() {
    use clap::Parser;
    let mut app = crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
    app.player = Some(automatically_moving_control());
    app.open_game_menu();
    assert!(app.player.as_ref().unwrap().auto_drag.is_some());
    app.close_game_menu();
    let p = app.player.as_mut().unwrap();
    for _ in 0..250 {
        p.tick_auto_drag(0.01);
    }
    assert!(p.auto_drag.is_none());
    assert!(p.vehicle.var("value").unwrap() > 0.95);
}

#[test]
fn a_missed_desktop_click_keeps_auto_drag_but_a_vr_click_stops_it() {
    let mut p = automatically_moving_control();
    let origin = p.vehicle.position;
    assert!(p.click(origin, Vec3::Z, 0.0).is_none());
    assert!(p.auto_drag.is_some());
    assert!(p.click_precise(origin, Vec3::Z, 0.0).is_none());
    assert!(p.auto_drag.is_none());
    assert_eq!(p.vehicle.var("releases"), Some(2.0));
}

#[test]
fn wheel_over_another_switch_preserves_desktop_auto_drag_and_cancels_it_in_vr() {
    let mut p = automatically_moving_control();
    let ty = Arc::make_mut(&mut p.vehicle.ty);
    ty.model.meshes[0].mouse_event = Some("other_switch".into());
    ty.meshes[0].data.positions = vec![
        Vec3::new(-0.5, 1.0, -0.5),
        Vec3::new(0.5, 1.0, -0.5),
        Vec3::new(0.0, 1.0, 0.5),
    ];
    ty.meshes[0].data.indices = vec![0, 1, 2];
    ty.meshes[0].data.ranges = vec![(0, 3, 0)];
    let origin = p.vehicle.position;
    let direction = p.vehicle.body_rotation().transform_vector3(Vec3::Y);
    assert_eq!(p.pick(origin, direction, 0.0), Some(0));
    p.wheel(origin, direction, 0.0, 40.0);
    assert!(p.auto_drag.is_some());
    p.wheel_precise(origin, direction, 0.0, 40.0);
    assert!(p.auto_drag.is_none());
}

#[test]
fn vr_menu_release_keeps_a_short_drag_and_stops_automatic_motion() {
    let mut p = player();
    p.drag(0.0, 0.5);
    p.release_for_menu(true);
    assert!((p.vehicle.var("value").unwrap() - 0.405).abs() < 1e-6);
    assert!(p.auto_drag.is_none());
    assert!(p.pressed_mesh.is_none());
    let mut moving = automatically_moving_control();
    moving.release_for_menu(true);
    assert!(moving.auto_drag.is_none());
    assert_eq!(moving.vehicle.var("releases"), Some(2.0));
}

#[test]
fn clicking_control_shared_by_two_meshes_toggles_both_model_only_variables_both_ways() {
    let seed = crate::schedule::tests::script_test_vehicle(
        "{init}\n0.42 (S.L.script_var)\n{end}\n",
        "script_var\n",
        "",
    );
    let mut ty = (*seed.ty).clone();
    let mesh_anims = [
        vec![],
        vec![omsi_model::Animation {
            variable: "script_var".into(),
            ..Default::default()
        }],
        vec![omsi_model::Animation {
            variable: "sched".into(),
            ..Default::default()
        }],
        vec![omsi_model::Animation {
            variable: "sched1".into(),
            ..Default::default()
        }],
    ];
    for anims in mesh_anims {
        ty.model.meshes.push(omsi_model::MeshDef {
            mouse_event: Some("cp_sched_toggle".into()),
            animations: anims,
            ..Default::default()
        });
        ty.meshes.push(omsi_sim::vehicle::VehicleMesh {
            def_index: ty.model.meshes.len() - 1,
            data: Default::default(),
            file: Default::default(),
            stamp: 0,
            materials: vec![],
            overrides: vec![],
            pivot: glam::Mat4::IDENTITY,
            viewpoint: 0,
            skin: vec![],
            keep_winding: false,
        });
    }
    let ty = Arc::new(ty);
    let mut vehicle =
        omsi_sim::VehicleInstance::new(ty.clone(), omsi_sim::VehicleHost::new(Default::default()));
    vehicle.mesh_props.resize_with(4, Default::default);
    let render = scene::VehicleRender {
        window_wipers: None,
        instances: vec![],
        far: vec![],
        own_materials: vec![],
        set: None,
        variants: vec![],
        text_textures: vec![],
        script_textures: vec![],
        shared_script: false,
        displays_far: false,
        display_tick: 0,
        skinned: vec![],
        damaged: vec![],
        glass_cracks: vec![],
        broken_panes: vec![],
        breaking: vec![],
        damage_originals: vec![],
        scratch_layers: vec![],
        wheels: vec![],
        hidden: false,
        interior_lamps: Default::default(),
        interior_blocks: Default::default(),
        own_set: None,
        ..Default::default()
    };
    let mut player = new_player(vehicle, render, vec![], vec![], false, &ty);

    assert_eq!(player.vehicle.var("sched"), None);
    assert_eq!(player.vehicle.var("sched1"), None);
    assert_eq!(player.vehicle.var("script_var"), Some(0.42));

    // First click: press mesh 0 (no animation of its own) and release (0 -> 1)
    player.pressed_mesh = Some(0);
    player.press_info = (false, 0.0);
    player.release();

    assert_eq!(player.vehicle.var("sched"), Some(1.0));
    assert_eq!(player.vehicle.var("sched1"), Some(1.0));
    assert_eq!(player.vehicle.var("script_var"), Some(0.42));

    // Second click: press mesh 1 (script-owned variable first) and release (1 -> 0)
    player.pressed_mesh = Some(1);
    player.press_info = (false, 0.0);
    player.release();

    assert_eq!(player.vehicle.var("sched"), Some(0.0));
    assert_eq!(player.vehicle.var("sched1"), Some(0.0));
    assert_eq!(player.vehicle.var("script_var"), Some(0.42));

    for target in [1.0, 0.0] {
        player.pressed_mesh = Some(0);
        player.press_info = (false, 0.0);
        player.release_precise();
        assert_eq!(player.vehicle.var("sched"), Some(target));
        assert_eq!(player.vehicle.var("sched1"), Some(target));
        assert_eq!(player.vehicle.var("script_var"), Some(0.42));
        assert!(player.auto_drag.is_none());
    }
}

#[test]
fn stop_brake_interlock_releases_held_brake_only_when_disengaging() {
    let mut vehicle = crate::schedule::tests::script_test_vehicle(
        "{trigger:bus_20h-switch}\n(L.L.bremse_halte_sw) ! (S.L.bremse_halte_sw)\n{end}\n\
         {trigger:cp_stop_brake_toggle}\n(L.L.bremse_halte_sw) ! (S.L.bremse_halte_sw)\n{end}\n",
        "bremse_halte_sw\nbremse_halte\n",
        "",
    );
    let ty = Arc::make_mut(&mut vehicle.ty);
    ty.model.meshes.push(omsi_model::MeshDef {
        mouse_event: Some("cp_stop_brake_toggle".into()),
        ..Default::default()
    });
    ty.meshes.push(omsi_sim::vehicle::VehicleMesh {
        def_index: 0,
        data: Default::default(),
        file: Default::default(),
        stamp: 0,
        materials: vec![],
        overrides: vec![],
        pivot: glam::Mat4::IDENTITY,
        viewpoint: 0,
        skin: vec![],
        keep_winding: false,
    });
    vehicle.mesh_props.resize_with(1, Default::default);
    let mut p = test_player(vehicle, vec![]);

    // 1. Keyboard engaging preserves held brake:
    p.axes.brake = 1.0;
    let was = omsi_sim::input::is_stop_brake_interlocked(&p.vehicle);
    assert!(!was);
    p.action("bus_20h-switch", true);
    omsi_sim::input::maybe_release_held_brake(&p.vehicle, &mut p.axes, was);
    assert_eq!(p.vehicle.var("bremse_halte_sw"), Some(1.0));
    assert_eq!(p.axes.brake, 1.0);

    // 2. Keyboard disengaging releases held brake even when bremse_halte is latched:
    p.vehicle.set_var("bremse_halte", 1.0);
    let was = omsi_sim::input::is_stop_brake_interlocked(&p.vehicle);
    assert!(was);
    p.action("bus_20h-switch", true);
    omsi_sim::input::maybe_release_held_brake(&p.vehicle, &mut p.axes, was);
    assert_eq!(p.vehicle.var("bremse_halte_sw"), Some(0.0));
    assert_eq!(p.vehicle.var("bremse_halte"), Some(1.0));
    assert_eq!(p.axes.brake, 0.0);

    // 2b. Keyboard disengaging preserves held brake if brake_key is actively held:
    p.action("bus_20h-switch", true); // engage again
    assert_eq!(p.vehicle.var("bremse_halte_sw"), Some(1.0));
    p.axes.brake = 0.8;
    p.axes.brake_key = true;
    let was = omsi_sim::input::is_stop_brake_interlocked(&p.vehicle);
    assert!(was);
    p.action("bus_20h-switch", true); // disengage
    assert_eq!(p.vehicle.var("bremse_halte_sw"), Some(0.0));
    omsi_sim::input::maybe_release_held_brake(&p.vehicle, &mut p.axes, was);
    assert_eq!(p.axes.brake, 0.8);
    p.axes.brake_key = false;

    // 3. Cab control (mouse click) engaging preserves held brake:
    p.axes.brake = 1.0;
    p.trigger_cab_control("cp_stop_brake_toggle");
    assert_eq!(p.vehicle.var("bremse_halte_sw"), Some(1.0));
    assert_eq!(p.axes.brake, 1.0);

    // (a frame passes between the clicks: a second click before it waits for it)
    p.vehicle.update(1.0 / 60.0);
    p.settle_click();

    // 4. Cab control (mouse click) disengaging releases held brake:
    p.trigger_cab_control("cp_stop_brake_toggle");
    assert_eq!(p.vehicle.var("bremse_halte_sw"), Some(0.0));
    assert_eq!(p.axes.brake, 0.0);
}

/// #3800: a click fires the switch's trigger and nothing else; the scripts act on it in the
/// next frame, with that frame's time (Omsi.exe 0x7bad78). The O305-based buses' charge
/// lamp, stock MAN SD `elec.osc` logic: the battery's voltage only moves with time, and a
/// frame of the scripts run with none at the click left it at the generator's, so the lamp
/// lit until the next frame.
#[test]
fn a_click_runs_no_frame_of_the_scripts_without_time() {
    let vehicle = crate::schedule::tests::script_test_vehicle(
        "{trigger:cp_n}\n1 (S.L.pressed)\n{end}\n\
         {trigger:ibox_taste_1}\n1 (S.L.flag)\n{end}\n\
         {trigger:ibox_taste_1_drag}\n0 (S.L.flag)\n{end}\n\
         {frame}\n\
         1 (L.S.Timegap) -3 * exp - 24 (L.L.bat) - * (L.L.bat) + (S.L.bat)\n\
         (L.L.gen) <\n\
         {if} 0 (S.L.lamp) (L.L.gen) (S.L.bat) {else} 1 (S.L.lamp) {endif}\n\
         (L.L.flag) {if} (L.L.typed) 1 + (S.L.typed) {endif}\n\
         {end}\n",
        "gen\nbat\nlamp\npressed\nflag\ntyped\n",
        "",
    );
    let mut p = test_player(vehicle, vec![]);
    p.vehicle.set_var("gen", 28.0);
    p.vehicle.set_var("bat", 28.0);
    let dt = 1.0 / 60.0;
    p.vehicle.update(dt);
    p.settle_click();
    assert_eq!(p.vehicle.var("lamp"), Some(0.0));
    p.trigger_cab_control("cp_n");
    assert_eq!(p.vehicle.var("pressed"), Some(1.0));
    assert_eq!(p.vehicle.var("lamp"), Some(0.0), "the click lit the lamp");
    p.vehicle.update(dt);
    p.settle_click();
    assert_eq!(p.vehicle.var("lamp"), Some(0.0));
    // a momentary key's flag is seen by one frame, then cleared (#744)
    p.trigger_cab_control("ibox_taste_1");
    p.release();
    assert_eq!(p.vehicle.var("flag"), Some(1.0));
    for _ in 0..3 {
        p.vehicle.update(dt);
        p.settle_click();
    }
    assert_eq!(p.vehicle.var("typed"), Some(1.0));
    assert_eq!(p.vehicle.var("flag"), Some(0.0));
    assert!(p.unframed_click.is_none());
}

/// Two taps on the ticket printer's keys before the next frame: each key's flag is read by
/// a frame of its own, in the order they were pressed, and no frame without time runs.
#[test]
fn two_taps_before_a_frame_both_reach_the_scripts_in_order() {
    let vehicle = crate::schedule::tests::script_test_vehicle(
        "{trigger:ibox_taste_1}\n1 (S.L.flag) 1 (S.L.digit)\n{end}\n\
         {trigger:ibox_taste_1_drag}\n0 (S.L.flag)\n{end}\n\
         {trigger:ibox_taste_2}\n1 (S.L.flag) 2 (S.L.digit)\n{end}\n\
         {trigger:ibox_taste_2_drag}\n0 (S.L.flag)\n{end}\n\
         {frame}\n\
         (L.S.Timegap) 0 = {if} (L.L.zero_frames) 1 + (S.L.zero_frames) {endif}\n\
         (L.L.flag) {if} (L.L.typed) 10 * (L.L.digit) + (S.L.typed) {endif}\n\
         {end}\n",
        "flag\ndigit\ntyped\nzero_frames\n",
        "",
    );
    let mut p = test_player(vehicle, vec![]);
    let dt = 1.0 / 60.0;
    p.trigger_cab_control("ibox_taste_1");
    p.release();
    p.trigger_cab_control("ibox_taste_2");
    p.release();
    for _ in 0..4 {
        p.vehicle.update(dt);
        p.settle_click();
    }
    assert_eq!(p.vehicle.var("typed"), Some(12.0), "both digits, in order");
    assert_eq!(p.vehicle.var("flag"), Some(0.0));
    assert_eq!(p.vehicle.var("zero_frames"), Some(0.0));
    assert!(p.unframed_click.is_none());
}

/// A quick tap on one control and a drag on another, both before the next frame: the
/// second control waits for the frame that read the first, and the motion that came while
/// it waited drags it, not the control let go before.
#[test]
fn a_drag_after_a_quick_tap_before_a_frame_moves_the_second_control() {
    let mut vehicle = crate::schedule::tests::script_test_vehicle(
        "{trigger:knob_drag}\n(L.L.value) (L.S.mouse_y) 100 / + (S.L.value)\n{end}\n\
         {trigger:lever_drag}\n(L.L.lever) (L.S.mouse_y) 100 / + (S.L.lever)\n{end}\n\
         {trigger:lever}\n(L.L.lever_pressed) 1 + (S.L.lever_pressed)\n{end}\n",
        "value\nlever\nlever_pressed\n",
        "",
    );
    let ty = Arc::make_mut(&mut vehicle.ty);
    for (k, ev) in ["knob", "lever"].into_iter().enumerate() {
        ty.model.meshes.push(omsi_model::MeshDef {
            mouse_event: Some(ev.into()),
            ..Default::default()
        });
        ty.meshes.push(omsi_sim::vehicle::VehicleMesh {
            def_index: k,
            data: Default::default(),
            file: Default::default(),
            stamp: 0,
            materials: vec![],
            overrides: vec![],
            pivot: glam::Mat4::IDENTITY,
            viewpoint: 0,
            skin: vec![],
            keep_winding: false,
        });
    }
    vehicle.mesh_props.resize_with(2, Default::default);
    let mut p = test_player(vehicle, vec![]);
    let dt = 1.0 / 60.0;
    p.click_target(crate::player::ClickTarget::Bus(0));
    p.release();
    p.click_target(crate::player::ClickTarget::Bus(1));
    p.drag(0.0, 50.0);
    assert_eq!(p.vehicle.var("lever_pressed"), Some(0.0), "the lever waits");
    for _ in 0..3 {
        p.vehicle.update(dt);
        p.settle_click();
    }
    assert_eq!(
        p.vehicle.var("value"),
        Some(0.0),
        "the knob let go is not dragged"
    );
    assert_eq!(p.vehicle.var("lever_pressed"), Some(1.0));
    assert!((p.vehicle.var("lever").unwrap() - 0.5).abs() < 1e-6);
    assert_eq!(p.pressed_mesh, Some(1));
}

#[test]
fn a_plain_switch_click_does_not_run_an_extra_frame_with_zero_timegap() {
    // The battery lamp of the O305-derived buses is worked out in the {frame}. Running that
    // frame a second time with Timegap 0 for a mouse click made it light for one frame; a
    // keyboard press never did (#3800). An ibox-style momentary flag waits for the next
    // regular frame too and is cleared after it (#744).
    let mut vehicle = crate::schedule::tests::script_test_vehicle(
        "{trigger:cp_gear_N}\n1 (S.L.clicked)\n{end}\n\
         {trigger:ibox_taste_A1}\n1 (S.L.ibox_flag)\n{end}\n\
         {trigger:ibox_taste_A1_drag}\n0 (S.L.ibox_flag)\n{end}\n\
         {frame}\n(L.S.Timegap) (S.L.gap_seen)\n{end}\n",
        "clicked\nibox_flag\ngap_seen\n",
        "",
    );
    vehicle.host.clock.timegap = 1.0 / 60.0;
    vehicle.set_var("gap_seen", 1.0 / 60.0);
    let ty = vehicle.ty.clone();
    let render = scene::VehicleRender {
        window_wipers: None,
        instances: vec![],
        far: vec![],
        own_materials: vec![],
        set: None,
        variants: vec![],
        text_textures: vec![],
        script_textures: vec![],
        shared_script: false,
        displays_far: false,
        display_tick: 0,
        skinned: vec![],
        damaged: vec![],
        glass_cracks: vec![],
        broken_panes: vec![],
        breaking: vec![],
        damage_originals: vec![],
        scratch_layers: vec![],
        wheels: vec![],
        hidden: false,
        interior_lamps: Default::default(),
        interior_blocks: Default::default(),
        own_set: None,
        ..Default::default()
    };
    let mut p = new_player(vehicle, render, vec![], vec![], false, &ty);

    p.trigger_cab_control("cp_gear_N");
    assert_eq!(p.vehicle.var("clicked"), Some(1.0));
    assert!(
        (p.vehicle.var("gap_seen").unwrap() - 1.0 / 60.0).abs() < 1e-6,
        "an ordinary switch must not run a zero-Timegap frame"
    );

    // the ibox flag is read by the next regular frame, then cleared (#744)
    p.vehicle.update(1.0 / 60.0);
    p.settle_click();
    p.trigger_cab_control("ibox_taste_A1");
    assert_eq!(p.vehicle.var("ibox_flag"), Some(1.0));
    p.vehicle.update(1.0 / 60.0);
    assert_eq!(
        p.vehicle.var("ibox_flag"),
        Some(1.0),
        "its frame saw the flag"
    );
    assert!(
        (p.vehicle.var("gap_seen").unwrap() - 1.0 / 60.0).abs() < 1e-6,
        "with a real Timegap"
    );
    p.settle_click();
    assert_eq!(
        p.vehicle.var("ibox_flag"),
        Some(0.0),
        "and is cleared right after it"
    );
}
