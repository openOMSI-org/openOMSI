use super::{DIRECT_DOOR_GROUPS, direct_door_buttons, touch_lock_angle, touch_steer_gain};
use std::time::Instant;

#[test]
fn direct_door_buttons_are_independent_zero_one_and_combined_two_three() {
    assert_eq!(
        DIRECT_DOOR_GROUPS,
        [
            &["bus_doorfront0"][..],
            &["bus_doorfront1"][..],
            &["bus_doorfront2", "bus_doorfront3"][..],
        ]
    );
    assert_eq!(
        direct_door_buttons([
            "bus_doorfront0",
            "bus_doorfront1",
            "bus_doorfront2",
            "bus_doorfront3",
            "bus_doorfront4"
        ]),
        vec![0, 1, 2]
    );
    assert_eq!(
        direct_door_buttons(["bus_doorfront3", "bus_doorfront1", "bus_doorfront4"]),
        vec![1, 2]
    );
    assert_eq!(
        direct_door_buttons(["BUS_DOORFRONT0", "bus_doorfront2", "bus_dooraft"]),
        vec![0, 2]
    );
    assert!(
        direct_door_buttons([
            "bus_doorfront4",
            "bus_doorfront5",
            "bus_doorfrontX",
            "bus_doorfront01"
        ])
        .is_empty()
    );
}

use crate::settings::Settings;

/// The cab panel's buttons stay on the screen, whatever its size: four across on a wide
/// one, fewer and wider on a phone held upright (they ran off both sides of it).
#[test]
fn the_panels_buttons_fit_the_screen() {
    for (w, h, u) in [
        (360.0, 800.0, 0.9),
        (412.0, 915.0, 1.03),
        (820.0, 1180.0, 1.35),
        (800.0, 360.0, 0.9),
        (320.0, 568.0, 0.85),
    ] {
        let rects = super::panel_rects(16, w, h, 14.0 * u, 21.0 * u, u);
        assert_eq!(rects.len(), 16);
        for r in &rects {
            assert!(
                r.x >= 0.0 && r.right() <= w + 0.5,
                "{w}x{h}: {r:?} is out sideways"
            );
            assert!(
                r.y >= 0.0 && r.bottom() <= h + 0.5,
                "{w}x{h}: {r:?} is out up or down"
            );
        }
    }
    let portrait = super::panel_rects(16, 360.0, 800.0, 12.6, 18.9, 0.9);
    let wide = super::panel_rects(16, 820.0, 1180.0, 18.9, 28.35, 1.35);
    assert!(
        portrait.iter().filter(|r| r.y == portrait[0].y).count()
            < wide.iter().filter(|r| r.y == wide[0].y).count()
    );
}

/// The information bar keeps to the gap between the buttons along the top (it lay under
/// them, its ends hidden, #1164), or goes under them where the gap is narrow.
#[test]
fn the_information_bar_keeps_clear_of_the_buttons_along_the_top() {
    assert_eq!(
        super::info_room(1280.0, 14.0, 278.0, 914.0, 56.0, 1.0),
        [286.0, 906.0, 14.0]
    );
    assert_eq!(
        super::info_room(720.0, 14.0, 278.0, 470.0, 56.0, 1.0),
        [14.0, 706.0, 64.0]
    );
}

#[test]
fn a_drag_scrolls_the_shell_in_pixels_at_any_screen_density() {
    // Finger up => negative wheel => the menu moves down.
    assert_eq!(super::touch_menu_scroll_lines(-84.0, 1.0), -2.0);
    assert_eq!(super::touch_menu_scroll_lines(84.0, 1.0), 2.0);
    // Twice the physical displacement at twice the scale is identical.
    assert_eq!(super::touch_menu_scroll_lines(-168.0, 2.0), -2.0);
    assert_eq!(super::touch_menu_scroll_lines(0.0, 2.0), 0.0);
}

#[test]
fn a_finger_resting_at_the_foot_of_a_pedal_presses_nothing() {
    assert_eq!(super::pedals::pedal_press(0.0, 0.15), 0.0);
    assert_eq!(super::pedals::pedal_press(0.14, 0.15), 0.0);
    assert!(super::pedals::pedal_press(0.3, 0.15) < 0.1);
    assert!(
        super::pedals::pedal_press(0.6, 0.15) > 0.3 && super::pedals::pedal_press(0.6, 0.15) < 0.6
    );
    assert_eq!(super::pedals::pedal_press(1.0, 0.15), 1.0);
    // a thumb near the top of the pedal is the floor (the kickdown wants exactly 1)
    assert_eq!(super::pedals::pedal_press(0.97, 0.15), 1.0);
    assert!(super::pedals::pedal_press(0.9, 0.15) < 1.0);
    // no rest zone: from the foot up
    assert_eq!(super::pedals::pedal_press(0.0, 0.0), 0.0);
    assert!(super::pedals::pedal_press(0.05, 0.0) > 0.0);
}

#[test]
fn the_screen_wheel_turns_as_the_wheel_settings_say() {
    let deg = |s: &Settings| touch_lock_angle(s).to_degrees().round();
    // "Full lock at: OMSI": the wheel's whole rotation is the lock, half of it each way
    assert_eq!(
        deg(&Settings {
            wheel_range: 900.0,
            wheel_lock: 0.0,
            ..Default::default()
        }),
        450.0
    );
    assert_eq!(
        deg(&Settings {
            wheel_range: 1800.0,
            wheel_lock: 0.0,
            ..Default::default()
        }),
        900.0
    );
    // a lock set of its own wins
    assert_eq!(
        deg(&Settings {
            wheel_range: 900.0,
            wheel_lock: 540.0,
            ..Default::default()
        }),
        270.0
    );
}

#[test]
fn the_screen_wheel_calms_down_at_speed() {
    assert_eq!(touch_steer_gain(0.0, true), 1.0);
    assert!((touch_steer_gain(50.0, true) - 0.62).abs() < 0.01);
    assert!(touch_steer_gain(50.0, true) < touch_steer_gain(20.0, true));
    assert_eq!(touch_steer_gain(-30.0, true), touch_steer_gain(30.0, true));
    assert_eq!(touch_steer_gain(f32::NAN, true), 1.0);
    assert_eq!(touch_steer_gain(80.0, false), 1.0);
}

/// The controls painted last are drawn again while nothing they are painted from changed
/// (painting them anew every frame cost 0.2 ms, #1519), and painted anew once it did.
#[test]
fn the_painted_controls_are_kept_until_something_changes() {
    use omsi_ui::Color;
    let mut t = super::Touch::new();
    let bg = Color::rgba(20, 20, 20, 0.5);
    t.painter.circle(glam::Vec2::ZERO, 10.0, bg);
    let len = t.painter.verts.len();
    t.painted = Some(super::paint::Painted {
        look: t.look(1.0, bg, None, false),
        buttons: t.buttons.clone(),
        len,
    });
    // the cursor of the last frame, painted after the controls, goes
    t.painter.circle(glam::Vec2::ONE, 4.0, bg);
    let now = t.look(1.0, bg, None, false);
    assert!(t.kept(&now));
    assert_eq!(t.painter.verts.len(), len);
    t.steer = 0.5;
    let now = t.look(1.0, bg, None, false);
    assert!(!t.kept(&now));
    assert!(t.painted.is_none());
    // a note that came up is painted, whatever else stayed
    t.steer = 0.0;
    t.painted = Some(super::paint::Painted {
        look: t.look(1.0, bg, None, false),
        buttons: t.buttons.clone(),
        len,
    });
    t.note = Some(("Gear".into(), 1.0));
    let now = t.look(1.0, bg, None, false);
    assert!(!t.kept(&now));
}

#[test]
fn a_see_through_control_is_blended_in_linear_light_in_a_picture() {
    // white at a fifth, premultiplied and sRGB-encoded (124), over mid grey (128)
    let mut base = vec![128, 128, 128, 255];
    super::composite(&mut base, &[124, 124, 124, 51]);
    assert!((160..=168).contains(&base[0]), "{}", base[0]);
}

/// The cab panel over the wheel and pedals: they no longer drive, and let go of what they
/// held (a touch outside the panel accelerated through the hidden pedals).
#[test]
fn the_open_cab_panel_puts_the_wheel_and_pedals_away() {
    let mut t = super::Touch::new();
    t.wheel_r = 70.0;
    t.throttle_r = omsi_ui::paint::Rect::new(700.0, 200.0, 60.0, 150.0);
    t.brake_r = omsi_ui::paint::Rect::new(620.0, 250.0, 70.0, 100.0);
    t.throttle = 0.8;
    t.steering = true;
    t.put_driving_away();
    assert_eq!((t.wheel_r, t.throttle_r.w, t.brake_r.w), (0.0, 0.0, 0.0));
    assert_eq!((t.throttle, t.brake), (0.0, 0.0));
    assert!(!t.steering);
}

#[test]
fn the_horn_shows_its_picture_only_away_from_the_wheels_middle() {
    let mut t = driving();
    let shown = |t: &super::Touch| t.plain_hub().is_none();
    assert!(!shown(&t));
    assert!(t.button_at(t.wheel_c).is_some());
    t.tilt = true;
    assert!(shown(&t), "no wheel on the screen");
    t.tilt = false;
    t.edit = Some(Default::default());
    let spot = super::layout::rb(400.0, 60.0, 19.0);
    let done = super::Btn::Edit(super::editor::Do::Add);
    super::layout::push(&mut t.buttons, done, spot, "", "", false, false);
    assert!(shown(&t), "to be moved in the editor");
    t.edit = None;
    let mut hud = TouchHud::default();
    let place = Place::new(glam::Vec2::new(0.75, 0.5), 1.0);
    hud.controls.insert("horn".into(), Some(place));
    t.arrange(&hud, glam::Vec2::new(800.0, 400.0));
    assert!(shown(&t));
}

#[test]
fn messages_stand_between_the_buttons_at_the_top_or_under_them() {
    let mut t = driving();
    t.enabled = true;
    t.size = (800.0, 400.0);
    t.info_room = Some([10.0, 790.0, 60.0]);
    t.top_gap = Some([250.0, f32::MAX, 52.0]);
    let spot = super::layout::rb(540.0, 32.0, 20.0);
    super::layout::push(&mut t.buttons, super::Btn::Map, spot, "", "", false, true);
    assert_eq!(t.notice_room(), Some([250.0, 520.0 - 6.0 * t.u, 12.0]));
    t.top_gap = Some([400.0, f32::MAX, 52.0]);
    assert_eq!(t.notice_room(), t.info_room);
    t.enabled = false;
    assert_eq!(t.notice_room(), None);
}

#[test]
fn the_lever_takes_the_gear_nearest_to_the_finger() {
    use super::Btn;
    let mut t = super::Touch::new();
    for (k, (action, letter)) in [
        ("automatic_R", "R"),
        ("automatic_N", "N"),
        ("automatic_D", "D"),
    ]
    .into_iter()
    .enumerate()
    {
        let rect = omsi_ui::paint::Rect::new(500.0, 100.0 + 36.0 * k as f32, 44.0, 36.0);
        let btn = Btn::Gear(action, letter);
        super::layout::push(&mut t.buttons, btn, rect, "", letter, false, false);
    }
    assert_eq!(t.lever_gear(110.0), None, "not a lever");
    t.lever = true;
    let at = |y| match t.lever_gear(y) {
        Some(Btn::Gear(_, letter)) => letter,
        other => panic!("{other:?}"),
    };
    assert_eq!([at(0.0), at(150.0), at(900.0)], ["R", "N", "D"]);
}

#[test]
fn a_new_button_leaves_the_spot_the_player_gave_to_another_control() {
    let screen = glam::Vec2::new(800.0, 400.0);
    let mut t = driving();
    let spot = super::layout::rb(240.0, 300.0, 19.0);
    super::layout::push(&mut t.buttons, super::Btn::Flash, spot, "", "", false, true);
    let mut hud = TouchHud::default();
    let at = |x, y| Some(Place::new(glam::Vec2::new(x, y), 1.0));
    hud.controls.insert("gears".into(), at(0.3, 0.75));
    t.arrange(&hud, screen);
    assert!(t.box_of("flash").is_none());
    let offered = |t: &super::Touch, kneels| -> Vec<_> {
        let missing = t.standard_missing(&hud, kneels);
        missing.into_iter().map(|c| c.0).collect()
    };
    assert_eq!(offered(&t, false), ["flash"]);
    assert_eq!(offered(&t, true), ["flash", "bus_kneel"]);

    let mut t = driving();
    super::layout::push(&mut t.buttons, super::Btn::Flash, spot, "", "", false, true);
    hud.controls.insert("flash".into(), at(0.3, 0.75));
    t.arrange(&hud, screen);
    assert!(t.box_of("flash").is_some(), "put there by the player");
}

#[test]
fn the_buttons_beside_a_wheel_at_the_right_edge_go_to_its_left() {
    assert_eq!(super::quick::beside(230.0, 38.0, 120.0, 800.0), 230.0);
    assert_eq!(super::quick::beside(830.0, 38.0, 720.0, 800.0), 610.0);
}

#[test]
fn the_kneeling_button_goes_with_the_doors() {
    let screen = glam::Vec2::new(800.0, 400.0);
    let doors = |to: f32| {
        let mut t = driving();
        for (btn, x) in [(super::Btn::BusKneel, 640.0), (super::Btn::Door(1), 700.0)] {
            let spot = super::layout::rb(x, 120.0, 20.0);
            super::layout::push(&mut t.buttons, btn, spot, "", "", false, true);
        }
        let mut hud = TouchHud::default();
        let place = Place::new(glam::Vec2::new(to / 800.0, 0.5), 1.0);
        hud.controls.insert("doors".into(), Some(place));
        t.arrange(&hud, screen);
        centre(&t, super::Btn::BusKneel)
    };
    assert_eq!(doors(400.0), glam::Vec2::new(340.0, 200.0));
    assert_eq!(doors(40.0), glam::Vec2::new(100.0, 200.0), "past the edge");
}

use omsi_input::touch_hud::{Place, TouchHud};

fn driving() -> super::Touch {
    let button = |btn, x: f32, y: f32| super::Button {
        btn,
        rect: omsi_ui::paint::Rect::new(x - 20.0, y - 20.0, 40.0, 40.0),
        icon: "",
        label: String::new(),
        on: false,
        round: true,
    };
    super::Touch {
        driving: true,
        wheel_c: glam::Vec2::new(120.0, 300.0),
        wheel_r: 80.0,
        throttle_r: omsi_ui::paint::Rect::new(720.0, 240.0, 60.0, 140.0),
        buttons: vec![
            button(super::Btn::Menu, 30.0, 30.0),
            button(super::Btn::Horn, 120.0, 300.0),
            button(super::Btn::BlinkLeft, 60.0, 210.0),
            button(super::Btn::Gear("automatic_N", "N"), 600.0, 200.0),
            button(super::Btn::Gear("automatic_D", "D"), 660.0, 200.0),
        ],
        ..super::Touch::new()
    }
}

fn centre(t: &super::Touch, btn: super::Btn) -> glam::Vec2 {
    let b = t.buttons.iter().find(|b| b.btn == btn).unwrap();
    b.rect.center()
}

#[test]
fn a_moved_wheel_takes_its_horn_and_stalks_along_unless_they_have_their_own_place() {
    let screen = glam::Vec2::new(800.0, 400.0);
    let mut hud = TouchHud::default();
    let at = |x, y| Some(Place::new(glam::Vec2::new(x, y), 1.0));
    hud.controls.insert("wheel".into(), at(0.5, 0.5));
    let mut t = driving();
    t.arrange(&hud, screen);
    assert_eq!(t.wheel_c, glam::Vec2::new(400.0, 200.0));
    assert_eq!(centre(&t, super::Btn::Horn), t.wheel_c);
    assert_eq!(
        centre(&t, super::Btn::BlinkLeft),
        glam::Vec2::new(340.0, 110.0)
    );

    hud.controls.insert("horn".into(), at(0.75, 0.5));
    let mut t = driving();
    t.arrange(&hud, screen);
    assert_eq!(centre(&t, super::Btn::Horn), glam::Vec2::new(600.0, 200.0));
    assert!(t.boxes().iter().any(|b| b.0 == "horn"));
}

#[test]
fn a_placed_control_grows_about_its_place_and_stays_on_the_screen() {
    let screen = glam::Vec2::new(800.0, 400.0);
    let mut hud = TouchHud::default();
    let corner = Some(Place::new(glam::Vec2::ZERO, 2.0));
    hud.controls.insert("gears".into(), corner);
    hud.controls.insert("wheel".into(), corner);
    let mut t = driving();
    t.arrange(&hud, screen);
    let (_, gears) = t.boxes().into_iter().find(|b| b.0 == "gears").unwrap();
    assert_eq!(
        (gears.x, gears.y, gears.w, gears.h),
        (0.0, 0.0, 200.0, 80.0)
    );
    assert_eq!((t.wheel_c, t.wheel_r), (glam::Vec2::splat(160.0), 160.0));
    let left = centre(&t, super::Btn::BlinkLeft);
    assert!(left.x >= 40.0 && left.y >= 40.0, "{left}");
}

#[test]
fn a_control_taken_off_is_gone_but_the_menu_always_stays() {
    let mut hud = TouchHud::default();
    for id in ["throttle", "gears", "menu", "wheel"] {
        hud.controls.insert(id.into(), None);
    }
    let mut t = driving();
    t.arrange(&hud, glam::Vec2::new(800.0, 400.0));
    assert_eq!((t.throttle_r.w, t.wheel_r), (0.0, 0.0));
    let left: Vec<_> = t.boxes().into_iter().map(|b| b.0).collect();
    assert_eq!(left, ["menu", "horn", "blink_left"]);
}

#[test]
fn a_finger_in_the_editor_takes_the_smallest_control_under_it() {
    let mut t = driving();
    t.edit = Some(Default::default());
    let p = glam::Vec2::new(65.0, 225.0);
    let (id, grip) = t.control_at(p).unwrap();
    assert_eq!((id, p + grip), ("blink_left", glam::Vec2::new(60.0, 210.0)));
    let rim = t.wheel_c + glam::Vec2::new(70.0, 0.0);
    assert_eq!(t.control_at(rim).unwrap().0, "wheel");
    assert_eq!(t.control_at(t.wheel_c).unwrap().0, "horn");
    assert!(t.control_at(glam::Vec2::new(400.0, 380.0)).is_none());
}

#[test]
fn a_finger_beside_or_under_the_wheel_turns_the_wheel_not_the_camera() {
    let mut t = driving();
    let near = |t: &super::Touch, x, y| t.by_the_wheel(glam::Vec2::new(x, y));
    for (x, y) in [(120.0, 185.0), (235.0, 300.0), (5.0, 398.0), (235.0, 398.0)] {
        assert!(near(&t, x, y), "{x},{y}");
    }
    for (x, y) in [
        (120.0, 170.0),
        (245.0, 300.0),
        (245.0, 398.0),
        (400.0, 200.0),
    ] {
        assert!(!near(&t, x, y), "{x},{y}");
    }
    t.tilt = true;
    assert!(!near(&t, 120.0, 300.0));
    t.tilt = false;
    t.wheel_r = 0.0;
    assert!(!near(&t, 120.0, 398.0));
}

#[test]
fn only_a_short_tap_beside_the_wheel_is_for_the_switch_behind_it() {
    let t = driving();
    let (rim, beside) = (glam::Vec2::new(200.0, 300.0), glam::Vec2::new(230.0, 300.0));
    assert!(t.on_the_wheel(rim) && t.by_the_wheel(rim));
    assert!(!t.on_the_wheel(beside) && t.by_the_wheel(beside));
    let finger = |moved, held| super::Touched {
        id: 1,
        start: beside,
        pos: beside,
        role: super::Role::Wheel(0.0, 110.0),
        moved,
        since: Instant::now() - std::time::Duration::from_millis(held),
    };
    assert!(finger(false, 100).tapped());
    assert!(!finger(true, 100).tapped());
    assert!(!finger(false, 600).tapped());
}

#[test]
fn a_button_of_the_bars_can_be_put_back_after_it_was_taken_off() {
    use super::Btn;
    for btn in [
        Btn::Menu,
        Btn::Camera,
        Btn::LookReset,
        Btn::LookLeft,
        Btn::LookRight,
        Btn::Map,
        Btn::Timetable,
        Btn::Panel,
        Btn::Hide,
        Btn::ParkingBrake,
        Btn::StopBrake,
        Btn::Horn,
        Btn::Flash,
        Btn::BusKneel,
    ] {
        let id = btn.id().unwrap();
        assert!(super::editor::STANDARD.iter().any(|s| s.0 == id), "{id}");
    }
}

#[test]
fn the_controls_leave_the_screen_while_the_trip_report_shows() {
    use clap::Parser;
    let mut app = crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
    app.input.touch.enabled = true;
    app.touch_layout_in(1600.0, 720.0);
    assert!(!app.input.touch.buttons.is_empty());
    app.menus.game_panels.trip = Some(omsi_trip_ui::TripReport::new(Default::default(), true));
    app.touch_layout_in(1600.0, 720.0);
    assert!(app.input.touch.buttons.is_empty() && !app.input.touch.driving);
}

#[test]
fn a_gamepad_puts_the_controls_away_until_a_finger_or_its_end() {
    let mut t = driving();
    (t.enabled, t.hidden) = (true, false);
    t.pad(false, true);
    assert!(!t.hidden, "a pad that only lies there changes nothing");
    t.pad(true, true);
    assert!(t.hidden);
    assert!(t.back_from_pad() && !t.hidden);
    t.pad(true, true);
    t.pad(false, false);
    assert!(!t.hidden, "the pad left");
    t.hidden = true;
    t.pad(true, true);
    t.pad(false, false);
    assert!(t.hidden, "the player put them away himself");
}

#[test]
fn a_touch_wins_over_a_stick_still_held() {
    use clap::Parser;
    let mut app = crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
    app.input.touch.enabled = true;
    app.input.touch.pad(true, true);
    assert!(app.input.touch.hidden);
    assert!(app.touch_ends_pad(), "while driving that is all it does");
    app.input.touch.pad(true, true);
    assert!(!app.input.touch.hidden, "the stick was not let go yet");
    app.input.touch.pad(false, true);
    app.input.touch.pad(true, true);
    assert!(app.input.touch.hidden, "used anew");
    app.menus.game_menu = Some(0);
    assert!(!app.touch_ends_pad(), "a menu's card takes the touch");
    assert!(!app.input.touch.hidden);
}

#[test]
fn the_stop_list_stays_left_of_the_pedals_and_doors() {
    let mut t = driving();
    (t.enabled, t.size) = (true, (800.0, 400.0));
    assert_eq!(t.right_side(), 220.0);
    t.top_gap = Some([200.0, 500.0, 230.0]);
    assert_eq!(t.right_side(), 80.0);
    t.driving = false;
    assert_eq!(t.right_side(), 0.0);
}

#[test]
fn the_panels_go_where_no_control_is() {
    let whole = [0.0, 0.0, 800.0, 400.0];
    let mut t = driving();
    (t.enabled, t.stick_r) = (true, 0.0);
    assert_eq!(t.free_room(whole), whole, "no bar: a menu is open");
    t.top_gap = Some([200.0, f32::MAX, 50.0]);
    assert_eq!(
        t.free_room(whole),
        [206.0, 56.0, 368.0, 344.0],
        "between the wheel and the gears"
    );
    let upright = [0.0, 0.0, 800.0, 1200.0];
    t.wheel_c.x = 300.0;
    t.wheel_r = 200.0;
    t.wheel_c.y = 1000.0;
    for b in t.buttons.iter_mut().skip(1) {
        b.rect.y += 700.0;
    }
    t.throttle_r.y += 700.0;
    assert_eq!(
        t.free_room(upright),
        [0.0, 56.0, 800.0, 738.0],
        "above them"
    );
    t.panel = true;
    assert_eq!(t.free_room(whole), whole);
}

#[test]
fn a_panel_is_one_fingers_until_it_lifts_or_the_game_goes_away() {
    use super::Role;
    use clap::Parser;
    let mut app = crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
    let p = glam::Vec2::new(100.0, 100.0);
    let finger = |id, role| super::Touched {
        id,
        start: p,
        pos: p,
        role,
        moved: false,
        since: std::time::Instant::now(),
    };
    app.input.touch.fingers = vec![finger(1, Role::Panel(true)), finger(2, Role::Brake)];
    app.integrations.plugin_panels.finger = true;
    assert!(app.panel_finger(p).is_none(), "beside the panels");
    assert!(
        app.integrations.plugin_panels.finger,
        "the first finger still holds it"
    );
    app.panels_lost();
    assert!(!app.integrations.plugin_panels.finger);
    assert_eq!(app.input.touch.fingers.len(), 1, "the pedal's stays");
}
