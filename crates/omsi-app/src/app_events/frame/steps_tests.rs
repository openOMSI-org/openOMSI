use super::*;
use glam::{DVec3, Vec3};

/// The enhanced shader's `pane_local` (03_surface.wgsl) on the values `dress_lighting` gives it
/// (`inside_a`, `inside_b`, `inside_c` as passes/setup.rs fills them, and `pane_tilt`).
fn shader_pane_local(l: &omsi_render::Lighting, world: DVec3) -> Vec3 {
    let (o, h, bb) = l.inside.unwrap();
    let bb = l.inside_glass.unwrap_or(bb);
    let d = (world - o).as_vec3();
    let (sh, ch) = (h as f32).to_radians().sin_cos();
    let v = Vec3::new(d.x * ch - d.y * sh, d.x * sh + d.y * ch, d.z);
    let t = l.pane_tilt;
    let p = Vec3::new(v.x, v.y * t[1] + v.z * t[0], v.z * t[1] - v.y * t[0]);
    let b = Vec3::new(p.x * t[3] - p.z * t[2], p.y, p.z * t[3] + p.x * t[2]);
    b - Vec3::new(bb[3], bb[4], bb[5])
}

fn tram(boogies: Option<f32>, bb: [f32; 6]) -> omsi_sim::VehicleInstance {
    tram_of(boogies, Some(bb), Vec::new())
}

fn tram_of(
    boogies: Option<f32>,
    bounding_box: Option<[f32; 6]>,
    mesh_boxes: Vec<(Vec3, Vec3)>,
) -> omsi_sim::VehicleInstance {
    let ty = std::sync::Arc::new(omsi_sim::VehicleType {
        def: omsi_vehicle::Vehicle {
            boogies,
            bounding_box,
            ..Default::default()
        },
        model: omsi_model::Model {
            meshes: vec![Default::default(); mesh_boxes.len()],
            ..Default::default()
        },
        model_dir: Default::default(),
        program: Default::default(),
        meshes: mesh_boxes.iter().map(|_| pane()).collect(),
        lod_meshes: Vec::new(),
        paint_schemes: Vec::new(),
        texchanges: Vec::new(),
        wheel_meshes: Vec::new(),
        suspension_axles: Vec::new(),
        missing_packs: Vec::new(),
        mesh_bounds: Vec::new(),
        mesh_boxes,
    });
    let mut v = omsi_sim::VehicleInstance::new(ty, omsi_sim::VehicleHost::new(Default::default()));
    v.position = DVec3::new(120.0, -45.0, 12.0);
    v.heading = 35.0;
    v.pitch = 7.0;
    v.bank = -4.0;
    v
}

/// A mesh of window glass with a rain layer.
fn pane() -> omsi_sim::vehicle::VehicleMesh {
    omsi_sim::vehicle::VehicleMesh {
        def_index: 0,
        data: Default::default(),
        file: Default::default(),
        stamp: 0,
        materials: Vec::new(),
        overrides: vec![omsi_model::MaterialDef {
            alphascale: Some("Rain_Window_Wiped_Wetness".into()),
            ..Default::default()
        }],
        pivot: glam::Mat4::IDENTITY,
        viewpoint: 0,
        skin: Vec::new(),
        keep_winding: false,
    }
}

#[test]
fn a_mirrors_eye_ahead_of_a_short_box_is_not_in_the_cab() {
    // (the Jelcz 120M3: its box ends 0.43 m behind its windscreen, and its inside mirror's eye
    // stands between the two. The shaders take the windscreen in, #4924; the eye stays out,
    // or the mirror's picture was sorted and lit as the cab's, at 0.06 ms a frame)
    let declared = [2.5, 11.8, 3.0, -0.05, -0.5, 2.28];
    let windscreen = (Vec3::new(-1.2, 5.6, 1.5), Vec3::new(1.2, 5.83, 2.7));
    let v = tram_of(None, Some(declared), vec![windscreen]);
    let mut l = omsi_render::Lighting::default();
    dress_lighting(
        &mut l,
        None,
        Some(&v),
        &crate::settings::Settings::default(),
    );
    assert_eq!(l.inside.map(|i| i.2), Some(declared));
    let glass = l.inside_glass.expect("the panes' box");
    assert!((glass[4] + glass[1] * 0.5 - 5.83).abs() < 1e-4, "{glass:?}");
}

#[test]
fn the_panes_frame_is_the_drawn_body_of_a_reversed_tram() {
    let bb = [2.4, 14.0, 3.2, 0.3, 1.2, 1.5];
    for boogies in [Some(-6.0), Some(6.0), None] {
        let v = tram(boogies, bb);
        let mut l = omsi_render::Lighting::default();
        dress_lighting(
            &mut l,
            None,
            Some(&v),
            &crate::settings::Settings::default(),
        );
        assert_eq!(l.inside_rotation, Some(v.body_rotation()));
        let rot = v.body_rotation();
        let c = Vec3::new(bb[3], bb[4], bb[5]);
        let (hx, hy, hz) = (bb[0] * 0.5, bb[1] * 0.5, bb[2] * 0.5);
        // (the windscreen's top, the rear window's foot, a side window and the box's centre)
        for m in [
            c + Vec3::new(0.2, hy, hz * 0.8),
            c + Vec3::new(-0.5, -hy, -hz * 0.5),
            c + Vec3::new(hx, 2.0, 0.4),
            c,
        ] {
            let world = v.position + rot.transform_vector3(m).as_dvec3();
            let got = shader_pane_local(&l, world);
            assert!(
                got.abs_diff_eq(m - c, 1e-3),
                "boogies {boogies:?}: model point {m} reaches the shader as {got}, not {}",
                m - c
            );
        }
    }
}

#[test]
fn a_vehicle_without_a_bounding_box_is_known_by_its_models_box() {
    // (the 71-623 tram declares no [boundingbox]: without a box the picture could not tell
    // its body from the street, and its classic headlight lit its own front, #4559)
    let body = (Vec3::new(-1.2, -6.5, 0.1), Vec3::new(1.2, 5.6, 3.3));
    let lamp = (Vec3::new(-0.1, 5.5, 1.0), Vec3::new(0.1, 5.7, 1.2));
    let v = tram_of(None, None, vec![body, lamp]);
    let mut l = omsi_render::Lighting::default();
    dress_lighting(
        &mut l,
        None,
        Some(&v),
        &crate::settings::Settings::default(),
    );
    let (o, h, bb) = l
        .inside
        .expect("the model's box stands in for the missing one");
    assert_eq!((o, h), (v.position, v.body_heading()));
    let want = [2.4, 12.2, 3.2, 0.0, -0.4, 1.7];
    for (got, want) in bb.iter().zip(want) {
        assert!((got - want).abs() < 1e-4, "box {bb:?}, not {want:?}");
    }
    assert_eq!(l.inside_rotation, Some(v.body_rotation()));
    // a declared box is still taken as it is
    let declared = [2.4, 14.0, 3.2, 0.3, 1.2, 1.5];
    let v = tram_of(None, Some(declared), vec![body]);
    dress_lighting(
        &mut l,
        None,
        Some(&v),
        &crate::settings::Settings::default(),
    );
    assert_eq!(l.inside.map(|i| i.2), Some(declared));
}

#[test]
fn ticketless_fares_do_not_count_as_tickets_sold_in_career() {
    let mut career = omsi_career::career::Career::default();
    let mut humans = crate::humans::Humans {
        sim: omsi_sim::people::PeopleSim::new(std::path::Path::new("/nonexistent"), 200),
    };
    humans.sim.ticket_cash = 3.5;
    humans.sim.fares_no_ticket = 1;
    assert_eq!(humans.tickets_sold, 0);

    career_from_humans(&mut career, &humans);
    assert_eq!(career.tickets.0, 0, "tickets sold in career remains 0");
    assert_eq!(
        career.tickets.1, 3.5,
        "cash collected from ticketless fare is recorded"
    );
    assert_eq!((humans.tickets_sold, humans.ticket_cash as f64), (0, 3.5));
    assert!(
        humans.sim.take_sales().is_empty(),
        "take_sales queue for plugins is empty on ticketless fares"
    );
}

#[test]
fn only_the_driver_who_ran_into_another_player_loses_points() {
    for struck in [false, true] {
        let mut career = omsi_career::career::Career::default();
        let vehicle = crate::schedule::tests::script_test_vehicle("", "", "");
        let mut p = crate::spawn::test_player(vehicle, vec![]);
        p.vehicle.physics.speed = 10.0;
        for _ in 0..100 {
            career_step(&mut career, &mut p, 3, false, 0.03, true);
        }
        let before = (career.harsh, career.driving_rating());
        p.vehicle
            .run_into_by_player(if struck { 1.0 } else { 0.0 });
        p.vehicle.last_crash = 90_000.0;
        p.vehicle.physics.speed = 2.0;
        assert!(career_step(&mut career, &mut p, 3, false, 0.03, true) > 0.0);
        assert_eq!(career.crashes[0], !struck as i32);
        let lost = before.1 - career.driving_rating();
        assert_eq!(career.harsh - before.0, !struck as i32);
        assert_eq!(lost > 0.0, !struck, "{lost}");
    }
}
