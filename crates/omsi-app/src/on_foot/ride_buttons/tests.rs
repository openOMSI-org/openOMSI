//! The stop buttons of the AI bus ridden in: pressed, let go and left behind.

use super::*;
use crate::on_foot::tests::walker;
use clap::Parser;

#[test]
fn only_the_passengers_buttons_are_theirs() {
    for theirs in [
        "int_haltewunsch",
        "door_haltewunsch_2",
        "Door_Halt_Kinderwagen",
        "door_rampenwunsch",
    ] {
        assert!(is_stop_button(theirs), "{theirs}");
    }
    for the_drivers in [
        "cp_haltewunsch_2",
        "cp_haltewunsch_deaktiviert",
        "drb_halt_next",
    ] {
        assert!(!is_stop_button(the_drivers), "{the_drivers}");
    }
}

/// The game with the player seated in an AI bus that has a stop button, held down. Its script
/// keeps the button's state in `pressed`.
fn riding() -> (App, u64) {
    use omsi_sim::traffic::{LaneBuilder, LaneKind};
    static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("omsi_ride_button_{}_{n}", std::process::id()));
    let map = root.join("maps/test/global.cfg");
    std::fs::create_dir_all(map.parent().unwrap()).unwrap();
    std::fs::write(&map, "[name]\nRide\n").unwrap();
    let world = crate::scene::World::open(&root, &map, 20261031).unwrap();
    let mut t = crate::traffic::Traffic::new(&root, &world, 0).unwrap();
    std::fs::remove_dir_all(root).unwrap();
    let lane = LaneBuilder::arc(DVec3::ZERO, 0.0, 200.0, 0.0, 0.0, LaneKind::Street, 3.0);
    t.net.lanes.push(lane);
    t.net.link(1.5);
    t.net.build_grid();
    t.net.compute_reach();
    let v = crate::schedule::tests::script_test_vehicle(
        "{trigger:int_haltewunsch}\n1 (S.L.pressed)\n{end}\n\
         {trigger:int_haltewunsch_off}\n0 (S.L.pressed)\n{end}\n",
        "pressed\n",
        "",
    );
    let (ty, street) = (v.ty.clone(), LaneKind::Street);
    let lane = t.net.lanes.len() - 1;
    let id = t.place_car(v, street, lane, 50.0, ty, 7, None, None, Some(0.0), None);
    let mut app = crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
    app.menus.game_menu = None;
    app.session.traffic = Some(t);
    let mut foot = walker();
    foot.inside = Some((BusId::Ai(id), Vec3::ZERO));
    app.session.on_foot = Some(foot);
    app.view = "foot".into();
    let button = (id, None, "int_haltewunsch".to_string());
    app.fire_in_ai_bus(&button, false);
    app.session.traffic.as_mut().unwrap().held_button = Some(button);
    assert_eq!(pressed(&app), Some(1.0), "the button is down");
    (app, id)
}

fn pressed(app: &App) -> Option<f32> {
    let cars = &app.session.traffic.as_ref()?.cars;
    cars.first()?.vehicle.var("pressed")
}

/// Let go of the mouse with the cursor by then over a scenery object's switch, or over the
/// navigator that takes the click for itself: the button comes up all the same.
#[test]
fn a_held_button_comes_up_whatever_the_cursor_is_over() {
    let (mut app, _) = riding();
    app.input.pressed_scenery_object = Some((7, "switch".into()));
    app.on_left(false);
    assert_eq!(pressed(&app), Some(0.0), "over a scenery object");

    let (mut app, _) = riding();
    let mut navigator = omsi_navigator::Navigator::new(true, 0.85, "bottom-left");
    navigator.toggle_map();
    app.menus.navigator = Some(navigator);
    app.on_left(false);
    assert_eq!(pressed(&app), Some(0.0), "over the open city map");
    assert!(app.session.traffic.as_ref().unwrap().held_button.is_none());
}

#[test]
fn a_held_button_comes_up_when_the_player_leaves_the_bus() {
    let (mut app, _) = riding();
    app.ride_button_frame();
    assert_eq!(pressed(&app), Some(1.0), "still aboard");
    app.session.on_foot.as_mut().unwrap().inside = None;
    app.ride_button_frame();
    assert_eq!(pressed(&app), Some(0.0), "stepped out");

    let (mut app, _) = riding();
    app.session.on_foot = None;
    app.ride_button_frame();
    assert_eq!(pressed(&app), Some(0.0), "back at the wheel");
}

/// The bus drives north and is drawn 20 cm behind where the simulation has it, the rider's eye
/// with it: the ray through a button on the screen meets it in the simulation too.
#[test]
fn the_ray_goes_to_the_bus_where_the_simulation_has_it() {
    let (bus, drawn_bus) = (DVec3::new(0.0, 100.0, 0.0), DVec3::new(0.0, 99.8, 0.0));
    let (head, button) = (DVec3::new(0.0, -2.0, 1.6), DVec3::new(0.3, -1.0, 1.2));
    let look = (button - head).as_vec3().normalize();
    let ray = (drawn_bus + head, look, 0.01);
    let (o, d, spread) = in_the_simulation(ray, drawn_bus + head, bus + head);
    let past = |o: DVec3| (bus + button - o).as_vec3().cross(d).length();
    assert!(past(ray.0) > 0.05, "as drawn, it runs past the button");
    assert!(past(o) < 1e-4, "{}", past(o));
    assert_eq!((d, spread), (look, 0.01));
}

/// A ray that meets the front part and the rear one: whichever has a stop button, and of two
/// the nearer.
#[test]
fn the_nearer_part_with_a_button_has_it() {
    let (front, rear) = ("front", "rear");
    assert_eq!(nearer(None, Some((1.5, rear))), Some(rear));
    assert_eq!(nearer(Some((1.5, front)), None), Some(front));
    assert_eq!(nearer(Some((1.5, front)), Some((0.6, rear))), Some(rear));
    assert_eq!(nearer(Some((0.6, front)), Some((1.5, rear))), Some(front));
    assert_eq!(nearer::<&str>(None, None), None);
}

/// Away from every exit a client is told where to stand, as with the keys, and asks for
/// nothing; alone or as the host there is no such limit.
#[test]
fn only_a_client_has_to_stand_at_an_exit() {
    let (mut app, id) = riding();
    app.service_msg = None;
    let service = omsi_sim::ai_traffic::bus_service::BusService::new(Vec::new());
    app.session.traffic.as_mut().unwrap().cars[0].bus = Some(Box::new(service));
    let rung = |app: &App| {
        let t = app.session.traffic.as_ref().unwrap();
        t.cars[0].bus.as_ref().unwrap().rung
    };
    assert!(!rung(&app));
    app.ask_for_the_next_stop(id);
    assert!(app.service_msg.is_none());
    assert!(rung(&app), "the bus knows that it has to stop");

    let mut lan = omsi_net::LanSession::host(0, "host", Default::default(), false).unwrap();
    lan.role = omsi_net::Role::Client;
    app.net.lan = Some(lan);
    app.ask_for_the_next_stop(id);
    assert!(app.service_msg.is_some(), "told to stand at an exit");
    assert!(app.session.on_foot.as_ref().unwrap().door_request.is_none());
}
