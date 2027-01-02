use super::*;
use crate::vehicle::tests::coupling_test_type;

/// Upright rectangles, each from a lower corner to an upper one, every one a material slot.
fn sheets(corners: &[(Vec3, Vec3)]) -> MeshData {
    let mut m = MeshData::default();
    for (slot, &(a, b)) in corners.iter().enumerate() {
        let first = m.positions.len() as u32;
        m.positions
            .extend([a, Vec3::new(b.x, b.y, a.z), b, Vec3::new(a.x, a.y, b.z)]);
        m.normals.extend([Vec3::Z; 4]);
        m.uvs.extend([glam::Vec2::ZERO; 4]);
        m.ranges.push((m.indices.len() as u32, 6, slot as u32));
        m.indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
    }
    m
}

fn add_mesh(ty: &mut VehicleType, file: &str, lo: Vec3, hi: Vec3) {
    let def_index = ty.model.meshes.len();
    ty.model.meshes.push(omsi_model::MeshDef {
        file: file.into(),
        ..Default::default()
    });
    ty.meshes.push(VehicleMesh {
        def_index,
        data: sheets(&[(lo, hi)]),
        file: PathBuf::from(file),
        stamp: 0,
        materials: Vec::new(),
        overrides: Vec::new(),
        pivot: Mat4::IDENTITY,
        viewpoint: 0,
        skin: Vec::new(),
        keep_winding: false,
    });
    ty.mesh_bounds.push((Vec3::ZERO, 0.0));
    ty.mesh_boxes.push((lo, hi));
}

fn bare_type() -> Arc<VehicleType> {
    let mut ty = coupling_test_type(None);
    let t = Arc::get_mut(&mut ty).unwrap();
    t.def.bounding_box = Some([2.5, 12.0, 3.0, 0.0, 0.0, 1.5]);
    t.model.meshes.clear();
    t.meshes.clear();
    t.mesh_bounds.clear();
    t.mesh_boxes.clear();
    ty
}

fn dents(marks: &[BodyMark]) -> Vec<VehicleDent> {
    marks
        .iter()
        .filter_map(|m| match m {
            BodyMark::Dent(d) => Some(*d),
            _ => None,
        })
        .collect()
}

#[test]
fn ai_impact_points_are_classified_by_body_zone() {
    let bb = [2.0, 4.0, 2.0, 0.0, 0.0, 1.0];
    assert_eq!(impact_zone(Vec3::new(0.0, 1.1, 0.5), bb), ImpactZone::Front);
    assert_eq!(impact_zone(Vec3::new(0.0, -1.1, 0.5), bb), ImpactZone::Rear);
    assert_eq!(impact_zone(Vec3::new(-0.8, 0.0, 0.5), bb), ImpactZone::Left);
    assert_eq!(impact_zone(Vec3::new(0.8, 0.0, 0.5), bb), ImpactZone::Right);
    assert_eq!(
        impact_zone(Vec3::new(0.0, 0.0, 0.5), bb),
        ImpactZone::Centre
    );
}

#[test]
fn ai_dynamic_impact_records_script_collision_state() {
    let mut v = VehicleInstance::new(
        coupling_test_type(None),
        VehicleHost::new(Default::default()),
    );
    v.receive_dynamic_impact(Vec3::new(-0.7, 0.0, 0.6), Vec3::X, 4.0, 20_000.0);
    assert!(v.collided);
    assert_eq!(v.host.coll_pos, [-0.7, 0.0, 0.6]);
    assert_eq!(v.host.coll_energy, 20.0);
    assert_eq!(v.last_impact, 20_000.0);
    assert_eq!(v.crashes, 1);
}

/// An AI car (its type loaded without CPU meshes: no bounding spheres) run into from
/// behind gets a dent in its body, pushed in the way the blow went - in every mesh the
/// blow reaches, by the same field, and in none it does not.
#[test]
fn an_ai_car_hit_from_behind_is_dented_inwards() {
    let mut ty = bare_type();
    let t = Arc::get_mut(&mut ty).unwrap();
    add_mesh(
        t,
        "body.o3d",
        Vec3::new(-1.2, -6.0, 0.3),
        Vec3::new(1.2, 6.0, 3.0),
    );
    add_mesh(
        t,
        "bumper_rear.o3d",
        Vec3::new(-1.2, -6.1, 0.3),
        Vec3::new(1.2, -5.8, 0.7),
    );
    add_mesh(
        t,
        "mirror.o3d",
        Vec3::new(1.2, 5.5, 2.0),
        Vec3::new(1.5, 5.8, 2.4),
    );
    let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
    v.receive_dynamic_impact(Vec3::new(0.0, -6.0, 0.6), Vec3::Y, 10.0, 50_000.0);
    let dents = dents(&v.take_body_marks());
    assert_eq!(dents.len(), 2, "{dents:?}");
    assert!(dents.iter().all(|d| d.dent.push.y > 0.99), "{dents:?}");
    assert!(dents.iter().all(|d| d.mesh < 2));
    assert_eq!(dents[0].dent.depth, dents[1].dent.depth);
}

/// The body and its windows give way together, glass that stays whole only a little; the
/// crumbs of a pane whose frame was bent never stay in it.
#[test]
fn the_glass_bends_with_the_body_round_it() {
    let mut ty = bare_type();
    let t = Arc::get_mut(&mut ty).unwrap();
    let (lo, hi) = (Vec3::new(1.15, 0.0, 1.0), Vec3::new(1.25, 1.0, 2.0));
    add_mesh(t, "side_window.o3d", lo, hi);
    add_mesh(t, "body.o3d", lo, hi);
    let whole = || VehicleInstance::new(ty.clone(), VehicleHost::new(Default::default()));
    let at = Vec3::new(1.25, 0.5, 1.5);
    for (speed, deepest) in [(3.0, 0.04), (9.0, 0.35)] {
        let mut v = whole();
        v.take_hit(at, Vec3::NEG_X, speed, 150_000.0, Vec3::ZERO);
        let dents = dents(&v.take_body_marks());
        assert_eq!(dents.iter().map(|d| d.mesh).collect::<Vec<_>>(), [0, 1]);
        assert!(
            dents.iter().all(|d| d.dent.max_depth == deepest),
            "{dents:?}"
        );
        assert_eq!(dents[0].dent.depth, dents[1].dent.depth);
    }
    for seed in 1..20 {
        let mut v = whole();
        v.damage.rng = seed;
        v.break_glass_for_impact(at, 9.0, 150_000.0);
        v.frame_drawn();
        v.break_found_panes();
        assert_eq!(v.damage.falling.len(), 1, "{seed}");
    }
}

#[test]
fn a_vehicle_that_refuses_damage_takes_none() {
    let mut ty = bare_type();
    let t = Arc::get_mut(&mut ty).unwrap();
    t.def.damage.off = true;
    add_mesh(
        t,
        "body.o3d",
        Vec3::new(-1.2, -6.0, 0.3),
        Vec3::new(1.2, 6.0, 3.0),
    );
    add_mesh(
        t,
        "windscreen.o3d",
        Vec3::new(-1.1, 5.9, 1.0),
        Vec3::new(1.1, 6.0, 2.6),
    );
    let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
    v.receive_dynamic_impact(Vec3::new(0.0, 6.0, 1.5), -Vec3::Y, 12.0, 300_000.0);
    assert!(v.take_body_marks().is_empty());
    assert!(v.take_broken_glass().is_empty());
    assert!(v.collided, "the collision scripts run as ever");
}

#[test]
fn a_windscreen_is_laminated_and_a_side_window_tempered() {
    let mut ty = bare_type();
    let t = Arc::get_mut(&mut ty).unwrap();
    add_mesh(
        t,
        "front_glass.o3d",
        Vec3::new(-1.1, 5.9, 1.0),
        Vec3::new(1.1, 6.0, 2.6),
    );
    add_mesh(
        t,
        "fenster_rechts.o3d",
        Vec3::new(1.2, 3.0, 1.2),
        Vec3::new(1.25, 5.0, 2.5),
    );
    add_mesh(
        t,
        "glass_door.o3d",
        Vec3::new(1.2, 4.0, 0.4),
        Vec3::new(1.25, 5.0, 2.5),
    );
    t.def
        .damage
        .glass
        .push(("glass_door.o3d".into(), GlassKind::None));
    let v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
    assert_eq!(v.glass_of(0, None), Some(Glass::Laminated));
    assert_eq!(v.glass_of(1, None), Some(Glass::Tempered));
    assert_eq!(v.glass_of(2, None), None);
}

#[test]
fn the_windscreen_of_a_mesh_of_all_windows_cracks_and_stays() {
    let mut ty = bare_type();
    let t = Arc::get_mut(&mut ty).unwrap();
    add_mesh(
        t,
        "windows.o3d",
        Vec3::new(-1.2, -6.0, 1.0),
        Vec3::new(1.2, 6.0, 2.6),
    );
    t.meshes[0].data = sheets(&[
        (Vec3::new(-1.1, 6.0, 1.0), Vec3::new(1.1, 6.0, 2.6)),
        (Vec3::new(1.2, 3.0, 1.2), Vec3::new(1.2, 5.0, 2.5)),
    ]);
    let struck = |point: Vec3| {
        let mut v = VehicleInstance::new(ty.clone(), VehicleHost::new(Default::default()));
        v.break_glass_for_impact(point, 9.0, 30_000.0);
        v
    };
    let mut v = struck(Vec3::new(-1.0, 6.0, 0.9));
    assert_eq!(v.take_broken_glass()[0].glass, Glass::Laminated);
    assert!(
        v.damage.falling.is_empty(),
        "a windscreen stays in its frame"
    );
    let mut v = struck(Vec3::new(1.2, 4.0, 1.1));
    assert_eq!(v.take_broken_glass()[0].glass, Glass::Tempered);
}

#[test]
fn the_drivers_place_is_round_the_wheel_on_either_side() {
    for side in [-1.0f32, 1.0] {
        let mut ty = bare_type();
        let t = Arc::get_mut(&mut ty).unwrap();
        let boxed = |x: f32, y: f32, z: f32, half: Vec3| {
            let c = Vec3::new(x * side, y, z);
            (c - half, c + half)
        };
        let (lo, hi) = boxed(0.7, 5.2, 1.4, Vec3::new(0.25, 0.25, 0.08));
        add_mesh(t, "a.o3d", lo, hi);
        // a dashboard deeper than usual, up to the windscreen
        let (lo, hi) = boxed(0.6, 5.45, 1.4, Vec3::new(0.6, 0.4, 0.5));
        add_mesh(t, "b.o3d", lo, hi);
        add_mesh(
            t,
            "c.o3d",
            Vec3::new(-1.25, -6.0, 0.2),
            Vec3::new(1.25, 6.0, 3.0),
        );
        let bare = VehicleInstance::new(ty.clone(), VehicleHost::new(Default::default()));
        assert_eq!(bare.cockpit(), None, "a car with no wheel to turn");
        let t = Arc::make_mut(&mut ty);
        let def = t.meshes[0].def_index;
        t.model.meshes[def].animations.push(omsi_model::Animation {
            kind: Some(omsi_model::AnimKind::Rot),
            variable: "Axle_Steering_0_L".into(),
            factor: 1450.0,
            ..Default::default()
        });
        let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
        let (lo, hi) = v.cockpit().unwrap();
        assert!((hi.y - 5.85).abs() < 1e-3, "{hi:?}");
        assert!(lo.x >= -1.23 && hi.x <= 1.23 && (lo.x + hi.x) * side > 0.0);
        v.dent_at(
            Vec3::new(0.7 * side, 6.0, 1.4),
            -Vec3::Y,
            12.0,
            900_000.0,
            1,
        );
        let dents = dents(&v.take_body_marks());
        assert_eq!(dents.iter().map(|d| d.mesh).collect::<Vec<_>>(), [2]);
        assert!(dents[0].dent.keep.is_some());
    }
}

#[test]
fn marks_taken_one_by_one_keep_their_order_and_wait() {
    let mut v = VehicleInstance::new(bare_type(), VehicleHost::new(Default::default()));
    let lost = |mesh| BodyMark::PaneLost {
        mesh,
        point: Vec3::ZERO,
    };
    v.marks.extend([lost(3), lost(1), lost(2)]);
    assert_eq!(v.next_body_mark(), Some((0, lost(3))));
    assert_eq!(v.take_body_marks(), [lost(1), lost(2)]);
    assert_eq!(v.next_body_mark(), None);
    assert!(v.next_broken_glass().is_none());
}

#[test]
fn a_severe_accident_marks_named_glass_meshes_broken_once() {
    let mut ty = bare_type();
    let t = Arc::get_mut(&mut ty).unwrap();
    for (file, x) in [
        ("windshield.o3d", 0.0),
        ("side_window.o3d", 5.0),
        ("rear_window.o3d", 1.2),
    ] {
        add_mesh(
            t,
            file,
            Vec3::new(x - 0.5, -0.5, 1.0),
            Vec3::new(x + 0.5, 0.5, 2.0),
        );
    }
    let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
    let impact = Vec3::new(0.0, 0.0, 1.5);
    v.break_glass_for_impact(impact, 3.9, 100_000.0);
    v.break_glass_for_impact(impact, 9.0, 11_000.0);
    assert!(v.take_broken_glass().is_empty());
    v.break_glass_for_impact(impact, 8.0, 20_000.0);
    let broken = v.take_broken_glass();
    assert_eq!(broken.iter().map(|g| g.mesh).collect::<Vec<_>>(), [0]);
    assert_eq!(broken[0].glass, Glass::Laminated);
    v.break_glass_for_impact(impact, 12.0, 80_000.0);
    let broken = v.take_broken_glass();
    assert_eq!(broken.iter().map(|g| g.mesh).collect::<Vec<_>>(), [2]);
    assert_eq!(broken[0].glass, Glass::Tempered);
    assert_eq!(v.damage.panes, 2);
}

#[test]
fn glass_breaks_the_frame_after_the_blow_and_ahead_of_its_dents() {
    let mut ty = bare_type();
    let t = Arc::get_mut(&mut ty).unwrap();
    let (lo, hi) = (Vec3::new(1.15, 0.0, 1.0), Vec3::new(1.25, 1.0, 2.0));
    add_mesh(t, "side_window.o3d", lo, hi);
    add_mesh(t, "body.o3d", lo, hi);
    let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
    v.take_hit(
        Vec3::new(1.25, 0.5, 1.5),
        Vec3::NEG_X,
        9.0,
        30_000.0,
        Vec3::ZERO,
    );
    for _ in 0..3 {
        v.update_damage(1.0 / 60.0);
        assert!(v.broken_glass.is_empty(), "a frame may take several steps");
    }
    assert!(v.next_broken_glass().is_none() && v.next_body_mark().is_none());
    v.update_damage(1.0 / 60.0);
    assert_eq!(v.next_broken_glass().map(|(_, g)| g.mesh), Some(0));
    assert!(v.next_body_mark().is_some());
}

#[test]
fn every_window_of_one_mesh_breaks_in_its_turn_and_only_once() {
    let mut ty = bare_type();
    let t = Arc::get_mut(&mut ty).unwrap();
    let (lo, hi) = (Vec3::new(1.2, -6.0, 1.2), Vec3::new(1.2, 6.0, 2.5));
    add_mesh(t, "windows.o3d", lo, hi);
    let window = |y: f32| (Vec3::new(1.2, y, 1.2), Vec3::new(1.2, y + 1.4, 2.5));
    t.meshes[0].data = sheets(&[-3.0, -1.5, 0.0, 1.5].map(window));
    let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
    let mut broken = |y: f32, energy: f32| {
        v.break_glass_for_impact(Vec3::new(1.25, y, 1.0), 9.0, energy);
        let mut at: Vec<_> = v.take_broken_glass().iter().map(|g| g.point.y).collect();
        let crack = v.take_glass_crack().is_some();
        at.sort_by(f32::total_cmp);
        assert_eq!(crack, !at.is_empty(), "heard when it breaks");
        at.iter()
            .map(|y| (y / 1.5).floor() as i32)
            .collect::<Vec<_>>()
    };
    assert_eq!(broken(0.7, 15_000.0), [0]);
    assert!(broken(0.7, 15_000.0).is_empty());
    assert_eq!(broken(-0.8, 15_000.0), [-1]);
    assert_eq!(
        broken(0.7, 300_000.0),
        [1],
        "its neighbours, the last one far off"
    );
    v.repair_damage();
    v.break_glass_for_impact(Vec3::new(1.25, 0.7, 1.0), 9.0, 15_000.0);
    assert_eq!(v.take_broken_glass().len(), 1, "whole again");
}

#[test]
fn the_glass_of_a_door_breaks_and_that_over_a_gauge_does_not() {
    let mut ty = bare_type();
    let t = Arc::get_mut(&mut ty).unwrap();
    for (file, x, size) in [("tuer.o3d", 1.2, 1.2), ("panel.o3d", 0.4, 0.2)] {
        let lo = Vec3::new(x, 4.0, 1.2);
        let hi = lo + Vec3::new(0.0, size, size);
        add_mesh(t, file, lo - Vec3::Z * size, hi);
        let mesh = t.meshes.last_mut().unwrap();
        mesh.data = sheets(&[(lo - Vec3::Z * size, lo + Vec3::Y * size), (lo, hi)]);
        mesh.materials = ["body.bmp", "Fenster_braun.tga"]
            .map(|texture| omsi_o3d::Material {
                diffuse: [1.0; 4],
                specular: [0.0; 3],
                emissive: [0.0; 3],
                specular_power: 0.0,
                texture: texture.into(),
                metallic_roughness: None,
            })
            .to_vec();
    }
    assert_eq!(ty.glass_slots(0), Some(vec![1]));
    let all_glass = Arc::get_mut(&mut ty).unwrap();
    all_glass.meshes[1].materials[0].texture = "Glas_innen.tga".into();
    assert!(glass::is_glass_mesh(&ty, &ty.meshes[1]) && ty.glass_slots(1).is_none());
    Arc::get_mut(&mut ty).unwrap().meshes[1].materials[0].texture = "body.bmp".into();
    let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
    assert!(!v.is_glass(0), "its sheet metal still dents");
    v.break_glass_for_impact(Vec3::new(1.2, 4.6, 1.0), 9.0, 200_000.0);
    let broken = v.take_broken_glass();
    assert_eq!(broken.iter().map(|g| g.mesh).collect::<Vec<_>>(), [0]);
    assert_eq!(broken[0].glass, Glass::Tempered);
    assert!(
        broken[0].point.z >= 1.2,
        "the glass, not the panel under it"
    );
}

#[test]
fn the_partitions_inside_do_not_break_unless_the_file_says_so() {
    let mut ty = bare_type();
    let t = Arc::get_mut(&mut ty).unwrap();
    let windows = (Vec3::new(1.2, -6.0, 1.2), Vec3::new(1.2, 6.0, 2.5));
    add_mesh(t, "fenster.o3d", windows.0, windows.1);
    let across = (Vec3::new(0.4, 0.5, 0.8), Vec3::new(1.13, 0.5, 2.2));
    add_mesh(t, "trennscheibe.o3d", across.0, across.1);
    let along = (Vec3::new(0.6, 0.0, 0.8), Vec3::new(0.6, 1.0, 2.2));
    add_mesh(t, "glas_innenraum.o3d", along.0, along.1);
    let by_the_windscreen = (Vec3::new(0.8, 5.0, 0.8), Vec3::new(0.8, 5.8, 2.2));
    add_mesh(
        t,
        "glas_fahrer.o3d",
        by_the_windscreen.0,
        by_the_windscreen.1,
    );
    let broken = |ty: &Arc<VehicleType>, y: f32| {
        let mut v = VehicleInstance::new(ty.clone(), VehicleHost::new(Default::default()));
        v.break_glass_for_impact(Vec3::new(1.25, y, 1.0), 12.0, 300_000.0);
        v.take_broken_glass()
            .iter()
            .map(|g| g.mesh)
            .collect::<Vec<_>>()
    };
    assert_eq!(broken(&ty, 0.5), [0]);
    assert_eq!(broken(&ty, 5.4), [0]);
    (Arc::get_mut(&mut ty).unwrap().def.damage.glass)
        .push(("trennscheibe.o3d".into(), GlassKind::Tempered));
    assert_eq!(broken(&ty, 0.5), [0, 1]);
}

#[test]
fn a_window_breaks_once_whichever_sheet_is_hit() {
    let mut ty = bare_type();
    let t = Arc::get_mut(&mut ty).unwrap();
    add_mesh(
        t,
        "windows.o3d",
        Vec3::new(1.1, 0.0, 1.2),
        Vec3::new(1.2, 3.0, 2.4),
    );
    let sheet = |x: f32, y: f32, edge: f32| {
        let lo = Vec3::new(x, y + edge, 1.2 + edge);
        (lo, lo + Vec3::new(0.0, 1.4 - 2.0 * edge, 1.2 - 2.0 * edge))
    };
    t.meshes[0].data = sheets(&[
        sheet(1.2, 0.0, 0.0),
        sheet(1.14, 0.0, 0.05),
        sheet(1.2, 1.5, 0.0),
    ]);
    let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
    for (x, energy, broken) in [(0.9, 15_000.0, 1), (1.25, 16_000.0, 0)] {
        v.break_glass_for_impact(Vec3::new(x, 0.6, 1.8), 9.0, energy);
        assert_eq!(v.take_broken_glass().len(), broken, "{x}");
    }
}

#[test]
fn of_a_traffic_vehicle_the_windows_break_where_hit_and_no_partition() {
    let mut ty = bare_type();
    let t = Arc::get_mut(&mut ty).unwrap();
    add_mesh(
        t,
        "windows.o3d",
        Vec3::new(1.2, -6.0, 1.2),
        Vec3::new(1.2, 6.0, 2.5),
    );
    add_mesh(
        t,
        "glas_innen.o3d",
        Vec3::new(0.6, 0.0, 0.8),
        Vec3::new(0.6, 1.0, 2.2),
    );
    for m in &mut t.meshes {
        m.data = omsi_geometry::MeshData {
            ranges: m.data.ranges.clone(),
            ..Default::default()
        };
    }
    assert!(ty.mesh_dropped(0) && ty.mesh_dropped(1));
    let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
    for (y, energy, broken) in [(0.5, 90_000.0, 1), (1.2, 95_000.0, 0), (4.0, 90_000.0, 1)] {
        v.break_glass_for_impact(Vec3::new(1.25, y, 1.5), 9.0, energy);
        let glass = v.take_broken_glass();
        assert_eq!(glass.len(), broken, "{y}");
        assert!(glass.iter().all(|g| g.mesh == 0));
    }
}

#[test]
fn the_view_gets_one_pane_a_frame_and_its_cracks_first() {
    let mut v = VehicleInstance::new(bare_type(), VehicleHost::new(Default::default()));
    for mesh in 0..2 {
        v.broken_glass.push_back(BrokenGlass {
            mesh,
            point: Vec3::ZERO,
            energy: 30_000.0,
            glass: Glass::Tempered,
            seed: 1,
        });
        let point = Vec3::ZERO;
        v.marks.push_back(BodyMark::PaneLost { mesh, point });
    }
    v.marks.push_back(BodyMark::Repaired);
    let mut frame = || {
        let (glass, marks) = v.next_damage();
        (glass.is_some(), marks.len())
    };
    let frames: Vec<_> = (0..5).map(|_| frame()).collect();
    assert_eq!(
        frames,
        [(true, 0), (true, 0), (false, 1), (false, 1), (false, 1)]
    );
}

#[test]
fn spent_crumbs_make_room_for_those_of_the_next_pane() {
    let mut v = VehicleInstance::new(bare_type(), VehicleHost::new(Default::default()));
    let before = v.particles.emitters.len();
    for _ in 0..3 {
        v.damage.falling.push(glass::Falling {
            mesh: 0,
            left: 0.0,
            point: Vec3::ZERO,
            pane: (Vec3::new(1.2, 0.0, 1.2), Vec3::new(1.2, 1.0, 2.0)),
        });
        v.drop_shattered_panes(0.1);
        assert_eq!(v.particles.emitters.len(), before + 1);
        v.particles.emitters[before].end_burst();
    }
}

#[test]
fn both_faces_of_a_shattered_pane_fall_together_or_stay() {
    let mut ty = bare_type();
    let t = Arc::get_mut(&mut ty).unwrap();
    let (lo, hi) = (Vec3::new(1.15, 3.0, 1.0), Vec3::new(1.25, 4.0, 2.0));
    add_mesh(t, "windows_ext.o3d", lo, hi);
    add_mesh(t, "windows_int.o3d", lo, hi);
    let mut fell = [0; 3];
    for seed in 1..200u32 {
        let mut v = VehicleInstance::new(ty.clone(), VehicleHost::new(Default::default()));
        v.damage.rng = seed.wrapping_mul(0x9e37_79b9);
        v.break_glass_for_impact(Vec3::new(1.2, 3.5, 1.5), 9.0, 30_000.0);
        assert_eq!(v.take_broken_glass().len(), 2);
        fell[v.damage.falling.len()] += 1;
        if let [a, b] = v.damage.falling[..] {
            assert_eq!(a.left, b.left, "at the same moment");
        }
    }
    assert_eq!(fell[1], 0, "one face left hanging: {fell:?}");
    assert!(fell[0] > 0 && fell[2] > fell[0], "{fell:?}");
}

#[test]
fn a_shattered_side_window_falls_out_and_scatters_its_crumbs() {
    let mut ty = bare_type();
    let t = Arc::get_mut(&mut ty).unwrap();
    add_mesh(
        t,
        "side_window.o3d",
        Vec3::new(1.2, 0.0, 1.2),
        Vec3::new(1.25, 2.0, 2.5),
    );
    let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
    v.damage.falling.push(glass::Falling {
        mesh: 0,
        left: 0.3,
        point: Vec3::new(1.25, 1.0, 1.8),
        pane: v.ty.mesh_boxes[0],
    });
    let emitters = v.particles.emitters.len();
    let lost = |m: &[BodyMark]| {
        m.iter()
            .any(|m| matches!(m, BodyMark::PaneLost { mesh: 0, point } if point.x > 1.2))
    };
    v.update_damage(0.2);
    assert!(!lost(&v.take_body_marks()));
    v.update_damage(0.2);
    assert!(lost(&v.take_body_marks()));
    assert_eq!(v.particles.emitters.len(), emitters + 1);
    let crumbs = &v.particles.emitters[emitters].def;
    assert!(
        crumbs.glass && crumbs.spread[1] > 0.4,
        "{:?}",
        crumbs.spread
    );
    assert!(crumbs.dir[0] > 0.0, "out of the bus: {:?}", crumbs.dir);
}

#[test]
fn an_engine_hit_runs_worse_and_smokes() {
    let mut ty = bare_type();
    let t = Arc::get_mut(&mut ty).unwrap();
    t.def.damage.engine = omsi_vehicle::EnginePlace::At([0.0, -5.2, 0.8]);
    let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
    assert_eq!(v.engine_torque_factor(), 1.0);
    // a blow at the front hardly reaches the engine at the back
    v.take_hit(
        Vec3::new(0.0, 6.0, 1.0),
        -Vec3::Y,
        6.0,
        100_000.0,
        Vec3::ZERO,
    );
    assert!(v.damage.engine < 0.01, "{}", v.damage.engine);
    // one into the engine bay does
    v.take_hit(
        Vec3::new(0.0, -6.0, 0.8),
        Vec3::Y,
        10.0,
        300_000.0,
        Vec3::ZERO,
    );
    assert!(v.damage.engine > 0.3, "{}", v.damage.engine);
    let f = v.engine_torque_factor();
    assert!(f > 0.0 && f < 0.95, "{f}");
    let emitters = v.particles.emitters.len();
    v.update_damage(0.05);
    assert_eq!(
        v.particles.emitters.len(),
        emitters + 1,
        "the smoke's emitter"
    );
    let smoke = &v.particles.emitters[emitters].def;
    assert!(smoke.pos[1] < -5.5, "out of the rear: {:?}", smoke.pos);
    assert!(matches!(smoke.freq.0, PsValue::Const(f) if f > 0.0));
    // wrecked: no torque at all
    v.damage.engine = 1.0;
    assert_eq!(v.engine_torque_factor(), 0.0);
    v.repair_damage();
    assert_eq!(v.engine_torque_factor(), 1.0);
    assert_eq!(v.take_body_marks(), [BodyMark::Repaired]);
}

#[test]
fn a_damaged_engine_loses_its_power_now_and_then_and_bucks() {
    let mut ty = bare_type();
    Arc::get_mut(&mut ty).unwrap().def.damage.engine =
        omsi_vehicle::EnginePlace::At([0.0, -5.2, 0.8]);
    let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
    v.damage.engine = 0.7;
    let full = v.engine_torque_factor();
    let (mut without, mut kicks, mut longest, mut run) = (0, 0, 0, 0);
    for _ in 0..6000 {
        v.update_damage(0.02);
        let weak = v.engine_torque_factor() < 0.2 * full;
        without += weak as u32;
        kicks += (!weak && v.damage.misfire > 0.0 && run > 0) as u32;
        run = if v.damage.misfire > 0.0 { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let share = without as f32 / 6000.0;
    assert!((0.05..0.3).contains(&share), "without power {share}");
    assert!((40..=115).contains(&longest), "{longest} frames of 20 ms");
    assert!(kicks > 20, "{kicks}");
    v.damage.misfire = 0.2;
    assert_eq!(
        v.engine_torque_factor(),
        0.0,
        "never pushed back from a stand"
    );
    v.physics.speed = 5.0;
    assert!(
        v.engine_torque_factor() < 0.0,
        "in gear it holds the bus back"
    );
    v.damage.engine = 0.2;
    for _ in 0..100 {
        v.update_damage(0.02);
        assert_eq!(v.damage.misfire, 0.0, "a light knock only takes some drive");
    }
}

#[test]
fn the_engines_smoke_leaves_outside_the_body() {
    let outlet = |y: f32| {
        let mut ty = bare_type();
        Arc::get_mut(&mut ty).unwrap().def.damage.engine =
            omsi_vehicle::EnginePlace::At([-0.3, y, 0.6]);
        let v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
        v.smoke_outlet(v.engine_place().unwrap()).0
    };
    assert!(outlet(-3.0).y < -6.0, "3 m from the rear, as in the EN92");
    assert!(outlet(4.0).y > 6.0);
    assert!(outlet(0.0).x < -1.25, "under the floor: out at the side");
}

#[test]
fn a_damaged_engine_blackens_its_exhaust_and_nothing_else() {
    let mut ty = bare_type();
    Arc::get_mut(&mut ty).unwrap().def.damage.engine =
        omsi_vehicle::EnginePlace::At([0.0, -5.2, 0.8]);
    let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
    let puff = |freq: &str| {
        let white = || (PsValue::Const(0.7), PsValue::Const(0.0));
        ParticleSystemDef {
            freq: (PsValue::Var(freq.into()), PsValue::Const(0.0)),
            life: (PsValue::Const(9.0), PsValue::Const(0.0)),
            alpha_initial: (PsValue::Const(0.5), PsValue::Const(0.0)),
            rgb: [white(), white(), white()],
            ..Default::default()
        }
    };
    let names = ["auspuff_freq", "Exhaust_freq", "tire_wet_freq"];
    v.particles = crate::particles::ParticleSet::new(names.map(puff).to_vec(), 7);
    let mut look = |engine: f32| {
        v.damage.engine = engine;
        for e in &mut v.particles.emitters {
            e.particles.clear();
        }
        let one = |_: &str| 1.0;
        v.particles.update(1.0, DVec3::ZERO, Mat4::IDENTITY, &one);
        v.blacken_smoke();
        [0, 1, 2].map(|i| {
            let p = &v.particles.emitters[i].particles[0];
            (p.color[0], p.alpha())
        })
    };
    let sound = look(0.0);
    assert_eq!(sound, [(0.7, 0.5); 3]);
    let hurt = look(0.8);
    for (color, alpha) in &hurt[..2] {
        assert!(*color < 0.05 && *alpha > 1.0, "{color} {alpha}");
    }
    assert_eq!(hurt[2], sound[2], "the wheels' spray stays as it is");
}

#[test]
fn without_a_known_engine_place_there_is_no_engine_damage() {
    let mut ty = bare_type();
    Arc::get_mut(&mut ty).unwrap().def.damage.engine = omsi_vehicle::EnginePlace::Auto;
    let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
    v.take_hit(
        Vec3::new(0.0, -6.0, 0.8),
        Vec3::Y,
        10.0,
        400_000.0,
        Vec3::ZERO,
    );
    assert_eq!(v.damage.engine, 0.0);
    v.update_damage(0.05);
    assert_eq!(v.damage.smoke, None);
}

#[test]
fn sliding_along_a_wall_leaves_a_long_scratch() {
    let mut ty = bare_type();
    let t = Arc::get_mut(&mut ty).unwrap();
    add_mesh(
        t,
        "body.o3d",
        Vec3::new(-1.2, -6.0, 0.3),
        Vec3::new(1.2, 6.0, 3.0),
    );
    let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
    v.physics.speed = 5.0;
    for _ in 0..20 {
        v.scrape(
            Vec3::new(1.25, 5.0, 1.0),
            -Vec3::X,
            Vec3::new(0.0, 5.0, 0.0),
        );
        v.update_damage(0.05);
        let (at, speed) = v.rubbing().expect("heard while it slides");
        assert!((at - v.position).length() > 5.0 && speed == 5.0);
    }
    for _ in 0..10 {
        v.update_damage(0.05);
    }
    assert!(v.rubbing().is_none(), "and silent once it is clear");
    let scratches: Vec<VehicleScratch> = v
        .take_body_marks()
        .into_iter()
        .filter_map(|m| match m {
            BodyMark::Scratch(s) => Some(s),
            _ => None,
        })
        .collect();
    assert!(!scratches.is_empty());
    let length: f32 = scratches
        .iter()
        .map(|s| s.scratch.from.distance(s.scratch.to))
        .sum();
    assert!(length > 3.0, "{length}");
    // back along the side from where it touched
    assert!(scratches.iter().all(|s| s.scratch.to.y < s.scratch.from.y));
    assert!(scratches.iter().all(|s| s.scratch.outward.x > 0.99));
}

#[test]
fn a_small_knock_rubs_the_paint_where_it_hit() {
    let mut ty = bare_type();
    let t = Arc::get_mut(&mut ty).unwrap();
    add_mesh(
        t,
        "body.o3d",
        Vec3::new(-1.2, -6.0, 0.3),
        Vec3::new(1.2, 6.0, 3.0),
    );
    let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
    let rear = Vec3::new(0.4, -6.0, 1.0);
    for _ in 0..12 {
        v.take_hit(rear, Vec3::Y, 0.6, 2_000.0, Vec3::new(0.0, -0.6, 0.0));
    }
    let marks = v.take_body_marks();
    assert_eq!(marks.len(), 12, "a rub each and no dent");
    for m in marks {
        let BodyMark::Scratch(VehicleScratch { scratch: s, .. }) = m else {
            panic!("{m:?}");
        };
        let length = s.from.distance(s.to);
        assert!((0.19..=0.41).contains(&length), "{length}");
        assert!((s.from.lerp(s.to, 0.5) - rear).length() < 1e-3);
        assert!((s.from.y - rear.y).abs() < 1e-3, "in the panel's plane");
    }
}

#[test]
fn a_rub_beside_a_wheel_marks_the_body_and_not_the_wheel() {
    let mut ty = bare_type();
    let t = Arc::get_mut(&mut ty).unwrap();
    add_mesh(
        t,
        "body.o3d",
        Vec3::new(-1.2, -6.0, 0.3),
        Vec3::new(1.2, 6.0, 3.0),
    );
    add_mesh(
        t,
        "wheel.o3d",
        Vec3::new(0.9, 2.5, 0.0),
        Vec3::new(1.2, 3.5, 1.0),
    );
    t.model.meshes[1].animations.push(omsi_model::Animation {
        variable: "Wheel_Rotation_0_R".into(),
        ..Default::default()
    });
    let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
    let side = Vec3::new(1.2, 3.0, 0.6);
    v.take_hit(side, Vec3::NEG_X, 0.6, 2_000.0, Vec3::ZERO);
    let marked: Vec<usize> = v
        .take_body_marks()
        .iter()
        .filter_map(|m| match m {
            BodyMark::Scratch(s) => Some(s.mesh),
            _ => None,
        })
        .collect();
    assert_eq!(marked, [0]);
}

#[test]
fn impact_with_a_fixed_object_breaks_only_the_nearby_window() {
    let mut ty = coupling_test_type(None);
    let ty_mut = Arc::get_mut(&mut ty).unwrap();
    ty_mut.def.bounding_box = Some([2.0, 2.0, 2.0, 0.0, 0.0, 1.0]);
    ty_mut.def.rolling_resistance = 0.0;
    ty_mut.model.meshes.clear();
    ty_mut.meshes.clear();
    ty_mut.mesh_boxes.clear();
    ty_mut.mesh_bounds.clear();
    for (file, x, y) in [
        ("front_window.o3d", 0.0, 1.0),
        ("side_window.o3d", 5.0, 0.0),
    ] {
        add_mesh(
            ty_mut,
            file,
            Vec3::new(x - 0.4, y - 0.1, 1.0),
            Vec3::new(x + 0.4, y + 0.1, 2.0),
        );
    }
    let mut bus = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
    bus.physics.mass_kg = 10_000.0;
    bus.dynamic_boxes.push(crate::collision::Obb::from_box(
        [1.0, 0.4, 2.0, 0.0, 0.0, 1.0],
        DVec3::new(0.0, 1.4, 0.0),
        0.0,
    ));
    bus.set_speed(10.0);

    bus.step_physics(0.1);

    let broken = bus.take_broken_glass();
    assert_eq!(broken.len(), 1, "{broken:?}");
    assert_eq!(broken[0].mesh, 0);
    assert_eq!(broken[0].energy, 500_000.0);
    assert!(broken[0].point.is_finite());
}

fn lit_bus() -> VehicleInstance {
    let mut ty = bare_type();
    let t = Arc::get_mut(&mut ty).unwrap();
    let lamp = |x: f32, y: f32| omsi_model::LightEnh2 {
        pos: [x, y, 0.7],
        dir: [0.0, y.signum(), 0.0],
        variable: "1".into(),
        factor: 1.0,
        ..Default::default()
    };
    t.model.meshes.push(omsi_model::MeshDef {
        light_enh_2: vec![lamp(0.9, 5.9), lamp(-0.9, 5.9), lamp(0.9, -5.9)],
        ..Default::default()
    });
    VehicleInstance::new(ty, VehicleHost::new(Default::default()))
}

#[test]
fn a_blow_puts_out_the_lamp_it_hits_and_no_other() {
    let mut v = lit_bus();
    let right = Vec3::new(1.0, 6.0, 0.7);
    v.take_hit(right, -Vec3::Y, 1.5, 9_000.0, Vec3::ZERO);
    assert!(
        v.damage.faults.lamps.is_empty(),
        "a small knock breaks no lamp"
    );
    v.take_hit(right, -Vec3::Y, 6.0, 150_000.0, Vec3::ZERO);
    let levels = |v: &VehicleInstance| [0, 1, 2].map(|k| v.lamp_level(0, k));
    assert_eq!(levels(&v), [0.0, 1.0, 1.0]);
    assert!(v.beam_out(0, Vec3::new(0.9, 6.0, 0.7)));
    assert!(!v.beam_out(0, Vec3::new(-0.9, 6.0, 0.7)));
    v.repair_damage();
    assert_eq!(levels(&v), [1.0; 3]);
}

#[test]
fn a_lamp_hit_less_hard_flickers() {
    let mut v = lit_bus();
    v.damage.faults.lamps = vec![0.6, 0.0, 0.0];
    let (mut dark, mut lit) = (0, 0);
    for _ in 0..600 {
        v.update_damage(0.05);
        if v.lamp_level(0, 0) < 0.5 {
            dark += 1;
        } else {
            lit += 1;
        }
        assert_eq!(v.lamp_level(0, 1), 1.0);
    }
    assert!(dark > 60 && lit > dark, "{dark} dark, {lit} lit");
}

#[test]
fn a_hard_blow_at_the_front_makes_the_steering_pull_and_then_jam() {
    let mut v = lit_bus();
    let settle = |v: &mut VehicleInstance, asked: f32| {
        (0..400).fold(0.0, |_, _| v.damaged_steering(asked, 0.02))
    };
    let hit = |v: &mut VehicleInstance, y: f32, energy: f32| {
        v.take_hit(
            Vec3::new(1.1, y, 0.8),
            -Vec3::Y * y.signum(),
            8.0,
            energy,
            Vec3::ZERO,
        );
    };
    hit(&mut v, -6.0, 500_000.0);
    hit(&mut v, 6.0, 30_000.0);
    assert_eq!(settle(&mut v, 0.0), 0.0, "not from behind, nor a knock");
    hit(&mut v, 6.0, 340_000.0);
    let pulls = settle(&mut v, 0.0);
    assert!((0.02..0.08).contains(&pulls), "to the side hit: {pulls}");
    let lock = settle(&mut v, -1.0);
    assert!((-0.85..-0.6).contains(&lock), "less lock: {lock}");
    let straight = settle(&mut v, -pulls / 0.75);
    assert!(straight.abs() < 0.01, "can be held straight: {straight}");
    hit(&mut v, 6.0, 900_000.0);
    assert_eq!(settle(&mut v, 1.0), straight, "jammed where it stood");
    v.repair_damage();
    assert_eq!(settle(&mut v, 1.0), 1.0);
}
