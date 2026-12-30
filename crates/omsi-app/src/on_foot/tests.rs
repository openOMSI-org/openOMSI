//! Tests of walking: steps, slopes, kneeling and the cab's sound.

use super::*;

pub(crate) fn walker() -> OnFoot {
    OnFoot {
        pos: DVec3::ZERO,
        heading: 0.0,
        vel: DVec2::ZERO,
        lift: 0.0,
        vz: 0.0,
        seat: None,
        inside: None,
        cam: FootCam::First,
        yaw: 0.0,
        pitch: 0.0,
        eye: None,
        eye_yaw: 0.0,
        lag: DVec3::ZERO,
        settle: 0.0,
        view_before: "driver".into(),
        figure: None,
        face_seat: false,
        transit: None,
        arrive: None,
        kneel: false,
        crouch: 0.0,
        door_request: None,
        door_request_send: 0.0,
        footing: None,
        bus_turn: None,
    }
}

/// Getting back into the bus after a walk restores the cab's angle and zoom, while taking
/// the wheel of a *different* placed bus starts that bus with its own camera state (#3922).
/// The test goes through the callers the fix changes, so a reset added back into either of
/// them makes it fail.
#[test]
fn reboarding_restores_the_look_but_a_new_bus_starts_fresh() {
    use clap::Parser;

    let mut app = crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
    let new_bus = || {
        crate::spawn::test_player(
            crate::schedule::tests::script_test_vehicle("", "", ""),
            vec![],
        )
    };
    app.player = Some(new_bus());
    app.session.placed.push(new_bus());
    app.view = "driver".into();
    app.cam.look = (25.0, -8.0);
    app.cam.look_smooth = (25.0, -8.0);
    app.cam.look_view = "driver#0".into();
    app.cam.view_zoom.insert("driver".into(), 0.7);
    app.cam.cam_zooms.insert("driver#0".into(), 0.7);

    // Walking puts the cab's angle aside; the walker looks straight ahead meanwhile.
    app.session.on_foot = Some(walker());
    app.view = "foot".into();
    crate::app_impl::sync_view_look(&mut app.cam, &app.view, app.player.as_ref());
    assert_eq!(app.cam.look, (0.0, 0.0));

    {
        let player = crate::app::PlayerPart {
            player: &mut app.player,
            placed: &mut app.session.placed,
            seat_bus: &mut app.session.seat_bus,
            safe_pose: &mut app.session.safe_pose,
            safe_age: &mut app.session.safe_age,
            pumping: &mut app.session.pumping,
        };
        let mut people = crate::app::PeoplePart {
            humans: &mut app.session.humans,
            humans_populate_t: &mut app.session.humans_populate_t,
            on_foot: &mut app.session.on_foot,
        };
        let mut view = crate::app::ViewPart {
            camera: &mut app.camera,
            cam: &mut app.cam,
            view: &mut app.view,
        };
        let mut ui = crate::app::UiPart {
            ui: &mut app.ui,
            photo: &mut app.photo,
            photo_settings: &mut app.photo_settings,
            devtools: &mut app.devtools,
            service_msg: &mut app.service_msg,
        };
        super::sit_at_the_wheel(&mut people, &mut view, &mut ui, &player);
    }
    assert_eq!(app.view, "driver");
    assert_eq!(app.cam.look, (25.0, -8.0), "the cab angle comes back");
    assert_eq!(app.cam.view_zoom.get("driver"), Some(&0.7), "and its zoom");

    // Taking the other bus is a vehicle change: it must not inherit the first bus's look.
    app.cam.look = (25.0, -8.0);
    app.cam.look_view = "driver#0".into();
    app.cam.view_zoom.insert("driver".into(), 0.7);
    {
        let mut player = crate::app::PlayerPart {
            player: &mut app.player,
            placed: &mut app.session.placed,
            seat_bus: &mut app.session.seat_bus,
            safe_pose: &mut app.session.safe_pose,
            safe_age: &mut app.session.safe_age,
            pumping: &mut app.session.pumping,
        };
        let mut people = crate::app::PeoplePart {
            humans: &mut app.session.humans,
            humans_populate_t: &mut app.session.humans_populate_t,
            on_foot: &mut app.session.on_foot,
        };
        let mut view = crate::app::ViewPart {
            camera: &mut app.camera,
            cam: &mut app.cam,
            view: &mut app.view,
        };
        let mut ui = crate::app::UiPart {
            ui: &mut app.ui,
            photo: &mut app.photo,
            photo_settings: &mut app.photo_settings,
            devtools: &mut app.devtools,
            service_msg: &mut app.service_msg,
        };
        super::take_placed(
            0,
            &mut player,
            &mut people,
            &mut view,
            &mut ui,
            &app.sound,
            &app.settings,
        );
    }
    assert_eq!(
        app.cam.look,
        (0.0, 0.0),
        "the new bus starts straight ahead"
    );
    assert_eq!(app.cam.look_smooth, (0.0, 0.0));
    assert!(!app.cam.view_looks.keys().any(|k| k.starts_with("driver#")));
    assert_eq!(app.cam.view_zoom.get("driver"), None);
}

/// The bus's sound fades in as the eyes come in through its wall, inside its box (and
/// a coupled part's), and not at all from outside.
#[test]
fn the_cab_is_heard_by_how_far_in_the_eyes_are() {
    let mut def = omsi_vehicle::Vehicle::default();
    def.bounding_box = Some([2.5, 12.0, 3.0, 0.0, -0.5, 1.5]);
    let ty = Arc::new(omsi_sim::VehicleType {
        def,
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
    });
    let mut v = omsi_sim::VehicleInstance::new(ty, omsi_sim::VehicleHost::new(Default::default()));
    v.position = DVec3::new(1200.0, -300.0, 40.0);
    v.heading = 30.0;
    let bb = v.ty.def.bounding_box.expect("a bounding box");
    let xf = v.world_transform();
    let at = |x: f32, y: f32| xf.transform_point3(glam::Vec3::new(x, y, bb[5])).as_dvec3();
    let wall = bb[3] + bb[0] * 0.5;
    assert_eq!(
        super::inside_amount(&v, at(wall + 1.0, bb[4])),
        0.0,
        "outside"
    );
    assert_eq!(super::inside_amount(&v, at(bb[3], bb[4])), 1.0, "the aisle");
    let half = super::inside_amount(&v, at(wall - super::CAB_SOUND_DEPTH * 0.5, bb[4]));
    assert!((half - 0.5).abs() < 0.02, "{half}");
}

/// Walking north up made-up ground: a 12 cm kerb is a step; a 55 degree embankment is
/// climbed one step high however finely it is walked; a 20 degree path all the way.
#[test]
fn embankments_stop_a_step_above_the_footing() {
    let kerb = |_: f64, y: f64| Some(if y >= 0.0 { 0.12 } else { 0.0 });
    assert!(
        ground_gradient(kerb, DVec2::new(3.0, 0.02), 0.12) <= MAX_WALK_GRADIENT,
        "a kerb is no embankment"
    );
    let slope = |deg: f64| move |_: f64, y: f64| Some(y.max(0.0) * deg.to_radians().tan());
    let walk_north = |ground: &dyn Fn(f64, f64) -> Option<f64>| {
        let (mut y, mut z) = (-0.8, 0.0);
        let mut footing = 0.0;
        for _ in 0..1000 {
            let next = DVec2::new(3.0, y + 0.005);
            let g = ground(next.x, next.y).unwrap();
            let gradient = ground_gradient(ground, next, g);
            if g - z > STEP || too_steep_to_climb(g, gradient, footing) {
                return z;
            }
            if gradient <= MAX_WALK_GRADIENT {
                footing = g;
            }
            (y, z) = (next.y, g);
        }
        z
    };
    let embankment = walk_north(&slope(55.0));
    // (its foot, within the half span the gradient is taken over, still gives footing)
    let foot_allowance = GRADIENT_HALF_SPAN * 55f64.to_radians().tan();
    assert!(
        embankment > STEP && embankment < STEP + foot_allowance,
        "climbed to {embankment:.2} m"
    );
    assert!(walk_north(&slope(20.0)) > 1.5, "the path");
}

/// C kneels: the eyes go down to about a metre over a moment (a picture from below,
/// #1148), the walk becomes a shuffle, and C again stands up; not on a seat.
#[test]
fn kneeling_lowers_the_eyes_and_slows_the_walk() {
    let mut f = walker();
    assert_eq!(f.eye_drop(), DVec3::ZERO);
    assert_eq!(f.pace(false), WALK);
    assert!(f.toggle_kneel() && f.kneel);
    f.ease_crouch(0.05);
    assert!(f.crouch > 0.2 && f.crouch < 0.9, "{}", f.crouch);
    for _ in 0..60 {
        f.ease_crouch(1.0 / 60.0);
    }
    assert_eq!(f.crouch, 1.0);
    assert_eq!(f.eye_drop().z, -KNEEL_DROP);
    assert_eq!((f.pace(false), f.pace(true)), (KNEEL_WALK, KNEEL_WALK));
    assert!(f.toggle_kneel() && !f.kneel);
    for _ in 0..60 {
        f.ease_crouch(1.0 / 60.0);
    }
    assert_eq!(f.eye_drop(), DVec3::ZERO);
    assert_eq!(f.pace(true), RUN);
    // (seated: nothing to kneel on)
    f.seat = Some((BusId::Player, 3));
    assert!(!f.toggle_kneel() && !f.kneel);
}

#[test]
fn an_ai_bus_is_ridden_from_its_inside_only_in_the_walkers_own_eyes() {
    let mut f = walker();
    assert_eq!(f.ridden_ai(), None);
    f.inside = Some((BusId::Ai(7), glam::Vec3::ZERO));
    assert_eq!(f.ridden_ai(), Some(7));
    f.inside = None;
    f.seat = Some((BusId::Ai(7), 2));
    assert_eq!(f.ridden_ai(), Some(7), "seated");
    f.cam = FootCam::Free;
    assert_eq!(f.ridden_ai(), None, "the free camera flies outside");
    f.cam = FootCam::First;
    f.settle = 0.5;
    assert_eq!(f.ridden_ai(), None, "still settling");
    f.settle = 0.0;
    f.seat = None;
    f.transit = Some(Transit::walk(
        DVec3::ZERO,
        DVec3::X,
        Some((BusId::Ai(7), glam::Vec3::ZERO)),
    ));
    assert_eq!(f.ridden_ai(), Some(7), "walking up the aisle");
    f.transit = Some(Transit::walk(DVec3::ZERO, DVec3::X, None));
    assert_eq!(f.ridden_ai(), None, "stepping out");
    f.transit = None;
    f.seat = Some((BusId::Player, 2));
    assert_eq!(f.ridden_ai(), None, "the own bus");
}

#[test]
fn the_walker_gets_up_to_pace_and_stops_over_steps_not_at_once() {
    let mut v = DVec2::ZERO;
    let want = DVec2::new(0.0, 1.4);
    // not at pace after a tenth of a second, at pace within half a second
    v = approach_velocity(v, want, 0.1, true);
    assert!(v.y > 0.2 && v.y < 0.5, "{v:?}");
    for _ in 0..40 {
        v = approach_velocity(v, want, 0.01, true);
    }
    assert!((v - want).length() < 1e-9);
    // stopping from a run takes more than a frame and less than a second
    let mut v = DVec2::new(0.0, 3.8);
    v = approach_velocity(v, DVec2::ZERO, 0.016, true);
    assert!(v.y > 3.5);
    for _ in 0..60 {
        v = approach_velocity(v, DVec2::ZERO, 1.0 / 60.0, true);
    }
    assert_eq!(v, DVec2::ZERO);
}

#[test]
fn a_turn_is_a_curve_with_no_speed_lost_to_a_snap() {
    // from walking north to walking east: the speed dips but never jumps
    let mut v = DVec2::new(0.0, 1.4);
    let want = DVec2::new(1.4, 0.0);
    let mut last = v;
    for _ in 0..200 {
        v = approach_velocity(v, want, 1.0 / 120.0, true);
        assert!((v - last).length() <= 6.5 / 120.0 + 1e-9);
        last = v;
    }
    assert!((v - want).length() < 1e-9);
}

#[test]
fn g_on_foot_sits_down_unless_it_is_the_get_up_chord() {
    use omsi_content::input::{KEY_CTRL, KEY_SHIFT};
    let bind = |modifier| {
        vec![omsi_content::KeyBinding {
            action: "get_up".into(),
            scan_code: 34,
            modifier,
        }]
    };
    let default = bind(KEY_CTRL | KEY_SHIFT);
    assert!(
        super::get_up_chord(&default, true, true),
        "Ctrl+Shift+G steps out"
    );
    assert!(
        !super::get_up_chord(&default, false, true),
        "Shift+G while running sits down"
    );
    assert!(!super::get_up_chord(&default, true, false));
    assert!(!super::get_up_chord(&default, false, false));
    assert!(
        super::get_up_chord(&bind(KEY_CTRL), true, false),
        "moved to Ctrl+G"
    );
    assert!(
        !super::get_up_chord(&[], true, true),
        "unbound: the walker keeps G"
    );
}

#[test]
fn foot_key_keeps_screenshot_chord_and_rebound_pause() {
    let mut app = crate::assemble_app(
        <crate::cli::Args as clap::Parser>::parse_from(["openomsi"]),
        Default::default(),
    );
    app.session.on_foot = Some(walker());
    let f6_scan = omsi_input::keys::dik_code(KeyCode::F6).unwrap();
    app.input
        .game_keys
        .retain(|b| !b.action.eq_ignore_ascii_case("sim_pause"));
    app.input.game_keys.push(omsi_content::KeyBinding {
        action: "sim_pause".into(),
        scan_code: f6_scan,
        modifier: 0,
    });
    assert!(!app.foot_key(KeyCode::KeyP, true, false, true, true));
    assert!(app.foot_key(KeyCode::KeyP, true, false, false, false));
    assert!(!app.foot_key(KeyCode::F6, true, false, false, false));
}

#[test]
fn touch_sit_is_only_offered_standing_inside_a_bus() {
    let mut f = walker();
    assert!(!f.can_touch_sit());
    f.inside = Some((BusId::Player, glam::Vec3::ZERO));
    assert!(f.can_touch_sit());
    f.seat = Some((BusId::Player, 0));
    assert!(!f.can_touch_sit());
    f.seat = None;
    f.cam = FootCam::Free;
    assert!(!f.can_touch_sit());
    f.cam = FootCam::First;
    f.transit = Some(Transit::walk(DVec3::ZERO, DVec3::X, None));
    assert!(!f.can_touch_sit());
}

/// The LAN walker position must follow the bus, not the old boarding point.
#[test]
fn walker_pose_follows_moving_bus() {
    use omsi_sim::people::cabin::{BusNow, Cabin, Seat};
    use omsi_sim::people::pax::Takes;
    use omsi_sim::people::{PeopleSim, remote_bus_id};

    let mut app = crate::assemble_app(
        <crate::cli::Args as clap::Parser>::parse_from(["openomsi"]),
        Default::default(),
    );

    let owner = 7;
    let bus = BusId::Ai(remote_bus_id(owner));
    let local = glam::Vec3::new(0.5, 2.0, 1.0);

    let cabin = Arc::new(Cabin {
        rail: false,
        accessible: false,
        ramp_mode: Default::default(),
        platform_mesh: None,
        ramp_trigger: String::new(),
        ramp_trigger_declared: false,
        wheelchair_paths: Vec::new(),
        data: Default::default(),
        graph: omsi_sim::crowd::PathGraph::new(vec![local], &[]),
        links: Vec::new(),
        link_pack: Vec::new(),
        step_packs: Vec::new(),
        entries: Vec::new(),
        exits: Vec::new(),
        desk: None,
        seats: vec![Seat {
            pos: local + glam::Vec3::Z * 0.45,
            floor: local,
            rot: 0.0,
            seated: true,
            height: 0.45,
            omsi_seat: 0,
            switch_var: None,
            taken_var: None,
            group: 0,
            wheelchair: false,
            preferential: false,
            part: 0,
        }],
        parts: Vec::new(),
        groups: 1,
        point_group: vec![0],
        link_room: Vec::new(),
        routes: Vec::new(),
        stampers: Vec::new(),
        sale: None,
        money_point: None,
        money_var: None,
        change_point: None,
        access_signals: Default::default(),
        access_entry: None,
        access_exit: None,
    });

    let mut people = PeopleSim::new(std::path::Path::new("/nonexistent"), 0);

    Arc::make_mut(&mut people.last_buses).push(BusNow {
        id: bus,
        cabin,
        pos: DVec3::ZERO,
        rot: glam::Mat4::IDENTITY,
        heading: 0.0,
        speed: 10.0,
        entry_open: Vec::new(),
        exit_open: Vec::new(),
        walk_open: None,
        interior: 0.0,
        air: Default::default(),
        half: DVec2::new(1.25, 6.0),
        centre: DVec2::ZERO,
        accel: DVec2::ZERO,
        trailers: Vec::new(),
        terminus: None,
        takes: Takes::Nobody,
        next_stop: None,
        places_off: Vec::new(),
        ramp_ready: true,
        ramp_doors_ready: Vec::new(),
        ramp_anchor: None,
        lift_at: None,
        served: None,
        route: None,
    });

    app.session.humans = Some(crate::humans::Humans { sim: people });

    let mut f = walker();
    f.pos = local.as_dvec3();
    f.seat = Some((bus, 0));
    f.cam = FootCam::Free;
    app.session.on_foot = Some(f);

    let before = app.walker_pose().unwrap();
    assert_eq!(before.x, 0.5);

    // Move the remote bus without updating OnFoot::pos.
    let humans = app.session.humans.as_mut().unwrap();
    Arc::make_mut(&mut humans.sim.last_buses)[0].pos = DVec3::new(2000.0, 300.0, 10.0);

    let pose = app.walker_pose().unwrap();
    assert_eq!(pose.x, 2000.5);
    assert_eq!(pose.y, 302.0);
    assert_eq!(pose.z, 11.0);
    assert!(pose.seated);

    let aboard = pose.aboard.unwrap();
    assert_eq!(aboard.owner, owner);
    assert_eq!(aboard.seat, Some(0));

    // Standing inside the same moving bus must also work.
    let f = app.session.on_foot.as_mut().unwrap();
    f.seat = None;
    f.inside = Some((bus, local));

    let pose = app.walker_pose().unwrap();
    assert_eq!(pose.x, 2000.5);
    assert_eq!(pose.y, 302.0);
    assert_eq!(pose.z, 11.0);
    assert!(!pose.seated);

    let aboard = pose.aboard.unwrap();
    assert_eq!(aboard.owner, owner);
    assert_eq!(aboard.seat, None);

    // Standing in a traffic bus: the others leave the figure out.
    app.session.on_foot.as_mut().unwrap().inside = Some((BusId::Ai(42), local));
    let pose = app.walker_pose().unwrap();
    assert!(pose.seated && pose.aboard.is_none());
    app.session.on_foot.as_mut().unwrap().inside = Some((bus, local));

    // Without the bus snapshot, keep the original walker position.
    let humans = app.session.humans.as_mut().unwrap();
    Arc::make_mut(&mut humans.sim.last_buses).clear();

    let pose = app.walker_pose().unwrap();
    assert_eq!(pose.x, 0.5);
    assert_eq!(pose.y, 2.0);
    assert_eq!(pose.z, 1.0);

    // Walking outside must retain the original vertical offset.
    let f = app.session.on_foot.as_mut().unwrap();
    f.inside = None;
    f.lift = 0.25;

    let pose = app.walker_pose().unwrap();
    assert_eq!(pose.x, 0.5);
    assert_eq!(pose.y, 2.0);
    assert_eq!(pose.z, 1.25);
    assert!(pose.aboard.is_none());
}

fn tick_app(app: &mut crate::App, dt: f32) {
    super::tick(&mut OnFootCx::of(&mut app.parts()), dt);
}

fn walking_app(f: OnFoot) -> crate::App {
    use clap::Parser;
    let mut app = crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
    app.view = "foot".into();
    app.paused = false;
    app.session.on_foot = Some(f);
    app
}

#[test]
fn the_keys_walk_and_turn_the_walker() {
    let mut app = walking_app(walker());
    app.input
        .keys
        .extend([KeyCode::KeyW, KeyCode::ArrowRight, KeyCode::ArrowUp]);
    for _ in 0..10 {
        tick_app(&mut app, 0.1);
    }
    let f = app.session.on_foot.as_ref().unwrap();
    assert!((f.yaw - 90.0).abs() < 0.01, "{}", f.yaw);
    assert!((f.pitch - 60.0).abs() < 0.01, "{}", f.pitch);
    assert!((f.heading - 90.0).abs() < 25.0, "{}", f.heading);
    assert!(
        f.pos.x > 0.3 && f.pos.y > 0.3 && f.pos.z == 0.0,
        "{}",
        f.pos
    );
    let at = f.pos;

    app.paused = true;
    tick_app(&mut app, 0.1);
    assert_eq!(app.session.on_foot.as_ref().unwrap().pos, at, "paused");
    app.paused = false;
    app.session.on_foot.as_mut().unwrap().cam = FootCam::Free;
    tick_app(&mut app, 0.1);
    assert_eq!(
        app.session.on_foot.as_ref().unwrap().pos,
        at,
        "the camera flies"
    );
}

#[test]
fn a_jump_comes_down_again() {
    let mut app = walking_app(OnFoot {
        vz: 3.0,
        ..walker()
    });
    tick_app(&mut app, 0.1);
    assert!(app.session.on_foot.as_ref().unwrap().lift > 0.1);
    for _ in 0..10 {
        tick_app(&mut app, 0.1);
    }
    let f = app.session.on_foot.as_ref().unwrap();
    assert_eq!((f.lift, f.vz), (0.0, 0.0));
}

/// A step taken by itself ends where it leads, and at a driver's place at the wheel the
/// frame after.
#[test]
fn a_step_to_the_wheel_ends_at_the_wheel() {
    let mut app = walking_app(OnFoot {
        transit: Some(Transit {
            then: Then::Wheel,
            ..Transit::walk(DVec3::ZERO, DVec3::new(0.0, 1.0, 0.5), None)
        }),
        ..walker()
    });
    app.input.keys.insert(KeyCode::KeyS);
    app.player = Some(crate::spawn::test_player(
        crate::schedule::tests::script_test_vehicle("", "", ""),
        vec![],
    ));
    tick_app(&mut app, 0.1);
    let f = app.session.on_foot.as_ref().unwrap();
    assert!(f.pos.y > 0.0 && f.pos.y < 1.0 && f.transit.is_some());
    app.input.keys.clear();
    tick_app(&mut app, 60.0);
    let f = app.session.on_foot.as_ref().unwrap();
    assert_eq!(f.pos, DVec3::new(0.0, 1.0, 0.5));
    assert!(f.transit.is_none() && f.arrive == Some(Then::Wheel));
    tick_app(&mut app, 0.1);
    assert!(app.session.on_foot.is_none());
    assert_eq!(app.view, "driver");
}

/// #5276: a tram whose files name no door by its cab is stepped out of beside it, and got
/// back into from there.
#[test]
fn a_tram_is_left_and_entered_by_its_cab() {
    let place = |rail: bool| {
        let mut v = crate::schedule::tests::script_test_vehicle("", "", "");
        let ty = std::sync::Arc::get_mut(&mut v.ty).expect("a type of its own");
        ty.def.bounding_box = Some([2.4, 14.0, 3.0, 0.0, 0.0, 1.5]);
        if rail {
            ty.def.kind = omsi_vehicle::VehicleKind::Other(2);
        }
        v.position = DVec3::new(100.0, 50.0, 0.0);
        v.heading = 90.0;
        v
    };
    let mut view = Default::default();
    let mut h = crate::humans::Humans::new(std::path::Path::new("/nonexistent"), &mut view);
    let tram = place(true);
    assert!(tram.ty.def.is_rail());
    // (headed east: the cab ahead of the middle, its right to the south)
    let cab = h.driver_place(&tram);
    assert!(cab.x > 104.0, "{cab:?}");
    for (side, south) in [(1.0, true), (-1.0, false)] {
        let out = super::cab::way_out(&mut h, None, &tram, &[], side, cab).expect("out");
        assert_eq!(out.y < 50.0, south, "{out:?}");
        assert!(
            (out.y - 50.0).abs() > 1.2 + RADIUS,
            "clear of the body: {out:?}"
        );
        assert!((out.x - cab.x).abs() < 0.5, "beside the cab: {out:?}");
        assert!(super::cab::gets_in(&mut h, &tram, out));
        assert!(super::cab::entrance(&mut h, &tram, out) < DOOR_REACH + 0.6);
    }
    // from the middle of the car nobody leaves by the cab, nor gets in there
    let middle = DVec3::new(100.0, 50.0, 0.0);
    assert!(super::cab::way_out(&mut h, None, &tram, &[], 1.0, middle).is_none());
    assert!(!super::cab::gets_in(&mut h, &tram, middle - DVec3::Y * 2.0));
    // a bus goes by its doors
    assert!(super::cab::way_out(&mut h, None, &place(false), &[], 1.0, cab).is_none());
}

/// A tram without a passenger cabin (#5276): out beside its cab, and G there is back at the
/// wheel.
#[test]
fn the_driver_gets_out_of_a_tram_without_a_cabin_and_in_again() {
    use clap::Parser;
    let mut app = crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
    app.settings.get_up = true;
    let mut tram = crate::schedule::tests::script_test_vehicle("", "", "");
    let def = &mut Arc::make_mut(&mut tram.ty).def;
    def.bounding_box = Some([2.4, 30.0, 3.4, 0.0, 0.0, 1.7]);
    def.cameras_driver = vec![omsi_vehicle::Camera {
        pos: [0.0, 9.0, 2.6],
        ..Default::default()
    }];
    app.player = Some(crate::spawn::test_player(tram, vec![]));
    app.get_up();
    let at = app.session.on_foot.as_ref().expect("on foot").pos;
    assert!(
        (at.x.abs() - 1.8).abs() < 0.01 && (at.y - 9.0).abs() < 0.01,
        "{at}"
    );
    assert!(app.foot_key(KeyCode::KeyG, true, false, false, false));
    assert!(app.session.on_foot.is_none(), "{:?}", app.service_msg);
}
