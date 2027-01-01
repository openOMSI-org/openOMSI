use super::*;
use crate::on_foot::tests::walker;
use clap::Parser;

fn quad(
    at: f32,
    half: f32,
    event: Option<&str>,
    def_index: usize,
) -> (omsi_sim::vehicle::VehicleMesh, omsi_model::MeshDef) {
    let data = omsi_geometry::MeshData {
        positions: vec![
            Vec3::new(-half, at, -half),
            Vec3::new(half, at, -half),
            Vec3::new(half, at, half),
            Vec3::new(-half, at, half),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
        ranges: vec![(0, 6, 0)],
        ..Default::default()
    };
    let material = omsi_o3d::Material {
        diffuse: [1.0; 4],
        specular: [0.0; 3],
        emissive: [0.0; 3],
        specular_power: 0.0,
        texture: "switch.dds".into(),
        metallic_roughness: None,
    };
    let mesh = omsi_sim::vehicle::VehicleMesh {
        def_index,
        data,
        file: Default::default(),
        stamp: 0,
        materials: vec![material],
        overrides: Vec::new(),
        pivot: glam::Mat4::IDENTITY,
        viewpoint: 0,
        skin: Vec::new(),
        keep_winding: false,
    };
    let def = omsi_model::MeshDef {
        mouse_event: event.map(str::to_string),
        ..Default::default()
    };
    (mesh, def)
}

fn bus_with_button(pos: DVec3, event: &str, wall_at: Option<f32>, button_at: f32) -> Player {
    let osc = format!(
        "{{trigger:{event}}}\n1 (S.L.pressed)\n{{end}}\n\
         {{trigger:{event}_drag}}\n(L.S.mouse_y) (S.L.dragged)\n{{end}}\n\
         {{trigger:{event}_off}}\n0 (S.L.pressed)\n{{end}}\n"
    );
    let mut v = crate::schedule::tests::script_test_vehicle(&osc, "pressed\ndragged\n", "");
    {
        let ty = std::sync::Arc::get_mut(&mut v.ty).unwrap();
        ty.def.bounding_box = Some([2.5, 10.0, 3.0, 0.0, 0.0, 1.5]);
        if let Some(at) = wall_at {
            let i = ty.meshes.len();
            let (m, d) = quad(at, 0.6, None, i);
            ty.meshes.push(m);
            ty.model.meshes.push(d);
            ty.mesh_bounds.push((Vec3::new(0.0, at, 0.0), 0.9));
        }
        let i = ty.meshes.len();
        let (m, d) = quad(button_at, 0.15, Some(event), i);
        ty.meshes.push(m);
        ty.model.meshes.push(d);
        ty.mesh_bounds.push((Vec3::new(0.0, button_at, 0.0), 0.25));
    }
    let mut v =
        omsi_sim::VehicleInstance::new(v.ty, omsi_sim::VehicleHost::new(Default::default()));
    v.position = pos;
    crate::spawn::test_player(v, vec![])
}

fn app() -> App {
    let mut app = crate::assemble_app(crate::Args::parse_from(["openomsi"]), Default::default());
    app.menus.game_menu = None;
    app.view = "foot".into();
    app
}

#[test]
fn outside_click_drag_and_release_operate_placed_bus_only() {
    let mut app = app();
    let own = bus_with_button(DVec3::new(10.0, 0.0, 0.0), "door_btn", None, 1.0);
    let placed = bus_with_button(DVec3::ZERO, "door_btn", None, 1.0);
    let uid = placed.uid;
    app.player = Some(own);
    app.session.placed.push(placed);

    let o = DVec3::ZERO;
    assert!(app.placed_bus_click_at(o, Vec3::Y, 0.0));
    assert_eq!(app.input.pressed_placed, Some(uid));
    assert!(app.input.dragging);
    assert_eq!(app.session.placed[0].vehicle.var("pressed"), Some(1.0));
    assert_eq!(
        app.player.as_ref().unwrap().vehicle.var("pressed"),
        Some(0.0)
    );

    app.session.placed[0].vehicle.update(1.0 / 60.0);
    app.session.placed[0].settle_click();
    app.input.drag_delta = (0.0, 12.0);
    app.drag_frame();
    assert_eq!(app.session.placed[0].vehicle.var("dragged"), Some(12.0));

    app.input.drag_delta = (0.0, 25.0);
    assert!(app.release_placed_bus(false, false));
    assert_eq!(app.session.placed[0].vehicle.var("dragged"), Some(25.0));
    assert_eq!(app.session.placed[0].vehicle.var("pressed"), Some(0.0));
    assert!(app.input.pressed_placed.is_none());
    assert!(!app.input.dragging);
}

#[test]
fn wall_blocks_outside_button_but_inside_placed_bus_reaches_it() {
    let mut app = app();
    let placed = bus_with_button(DVec3::ZERO, "dash_sw", Some(0.8), 1.2);
    let uid = placed.uid;
    app.session.placed.push(placed);

    assert!(
        app.placed_control_at_ray(DVec3::ZERO, Vec3::Y, 0.0)
            .is_none()
    );
    assert!(!app.placed_bus_click_at(DVec3::ZERO, Vec3::Y, 0.0));

    let mut foot = walker();
    foot.inside = Some((BusId::Ai(placed_bus_id(uid)), Vec3::ZERO));
    app.session.on_foot = Some(foot);
    assert!(is_inside_placed(
        &app.view,
        app.session.on_foot.as_ref(),
        uid
    ));
    assert!(!is_inside_placed(
        "driver",
        app.session.on_foot.as_ref(),
        uid
    ));
    assert!(!is_inside_placed(
        &app.view,
        app.session.on_foot.as_ref(),
        uid + 1
    ));

    let hit = app
        .placed_control_at_ray(DVec3::ZERO, Vec3::Y, 0.0)
        .unwrap();
    assert_eq!(hit.uid, uid);
    assert!(hit.inside);
    assert_eq!(hit.label.as_deref(), Some("dash_sw"));
    assert!(app.placed_bus_click_at(DVec3::ZERO, Vec3::Y, 0.0));
    assert_eq!(app.session.placed[0].vehicle.var("pressed"), Some(1.0));
}

#[test]
fn out_of_reach_and_remote_bus_reject_placed_controls() {
    let mut app = app();
    app.session.placed.push(bus_with_button(
        DVec3::new(0.0, 20.0, 0.0),
        "door_btn",
        None,
        1.0,
    ));
    assert!(
        app.placed_control_at_ray(DVec3::ZERO, Vec3::Y, 0.0)
            .is_none()
    );

    app.session.placed[0].vehicle.position = DVec3::ZERO;
    app.net.inside_remote = Some(2);
    assert!(
        app.placed_control_at_ray(DVec3::ZERO, Vec3::Y, 0.0)
            .is_none()
    );
    assert!(!app.placed_bus_click_at(DVec3::ZERO, Vec3::Y, 0.0));
}

#[test]
fn menu_open_keeping_and_missing_placed_bus_release_cleanly() {
    let mut app = app();
    app.session
        .placed
        .push(bus_with_button(DVec3::ZERO, "door_btn", None, 1.0));
    assert!(app.placed_bus_click_at(DVec3::ZERO, Vec3::Y, 0.0));
    app.session.placed[0].vehicle.update(1.0 / 60.0);
    app.session.placed[0].settle_click();
    app.open_game_menu();
    assert!(app.input.pressed_placed.is_none());
    assert!(!app.input.dragging);
    assert_eq!(app.session.placed[0].vehicle.var("pressed"), Some(0.0));

    assert!(app.placed_bus_click_at(DVec3::ZERO, Vec3::Y, 0.0));
    app.session.placed[0].vehicle.update(1.0 / 60.0);
    app.session.placed[0].settle_click();
    assert!(app.release_placed_bus(true, false));
    assert_eq!(app.session.placed[0].vehicle.var("pressed"), Some(1.0));

    assert!(app.placed_bus_click_at(DVec3::ZERO, Vec3::Y, 0.0));
    app.session.placed.clear();
    assert!(app.release_placed_bus(false, false));
    assert!(app.input.pressed_placed.is_none());
    assert!(!app.input.dragging);
}

#[test]
fn wheel_and_closer_bus_priority_work_on_placed_buses() {
    let mut app = app();
    let own = bus_with_button(DVec3::new(0.0, 2.0, 0.0), "own_sw", None, 1.0);
    let placed = bus_with_button(DVec3::ZERO, "parked_sw", None, 1.0);
    app.player = Some(own);
    app.session.placed.push(placed);
    assert!(app.placed_bus_wheel_at(DVec3::ZERO, Vec3::Y, 0.0, -40.0));
    assert_eq!(app.session.placed[0].vehicle.var("dragged"), Some(-40.0));
    assert_eq!(app.session.placed[0].vehicle.var("pressed"), Some(0.0));
    assert!(app.placed_bus_click_at(DVec3::ZERO, Vec3::Y, 0.0));
    assert_eq!(app.session.placed[0].vehicle.var("pressed"), Some(1.0));
    assert_eq!(
        app.player.as_ref().unwrap().vehicle.var("pressed"),
        Some(0.0)
    );
}

#[test]
fn own_bus_closer_control_keeps_click_over_placed_bus_behind_it() {
    let mut app = app();
    let own = bus_with_button(DVec3::ZERO, "own_sw", None, 0.5);
    let placed = bus_with_button(DVec3::new(0.0, 2.0, 0.0), "parked_sw", None, 1.0);
    app.player = Some(own);
    app.session.placed.push(placed);
    app.cam.in_cab = true;
    app.view = "driver".into();
    assert!(
        app.placed_control_at_ray(DVec3::ZERO, Vec3::Y, 0.0)
            .is_none()
    );
    assert!(!app.placed_bus_click_at(DVec3::ZERO, Vec3::Y, 0.0));
}
