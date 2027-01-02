use super::*;
use glam::vec3;
use omsi_sim::vehicle::VehicleDent;

/// A wall of quads in the plane x = 0, each from `y` to `y + 1` and 1 m high.
fn wall(quads: &[f32]) -> MeshData {
    let mut m = MeshData::default();
    for &y in quads {
        let base = m.positions.len() as u32;
        m.positions.extend(
            [(y, 0.0), (y + 1.0, 0.0), (y + 1.0, 1.0), (y, 1.0)].map(|(y, z)| vec3(0.0, y, z)),
        );
        m.normals.extend([Vec3::X; 4]);
        m.uvs.extend([glam::Vec2::ZERO; 4]);
        m.indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
    }
    m.ranges = vec![(0, m.indices.len() as u32, 0)];
    m
}

fn dent(mesh: usize, y: f32, seed: u32) -> Blow {
    Blow::Mark(BodyMark::Dent(VehicleDent {
        mesh,
        glass: false,
        dent: Dent {
            point: vec3(0.0, y, 0.5),
            push: -Vec3::X,
            depth: 0.2,
            radius: 1.0,
            max_depth: 0.3,
            seed,
            keep: None,
        },
    }))
}

fn pane(y: f32) -> BrokenGlass {
    BrokenGlass {
        mesh: 0,
        point: vec3(0.0, y, 0.5),
        energy: 50_000.0,
        glass: Glass::Tempered,
        seed: 1,
    }
}

fn falls(y: f32) -> Blow {
    Blow::Mark(BodyMark::PaneLost {
        mesh: 0,
        point: vec3(0.0, y, 0.5),
    })
}

/// What the game does with `blows`, without drawing it.
fn take(render: &mut VehicleRender, models: &[MeshData], blows: &[Blow]) -> Vec<Shaped> {
    render.waiting.extend(blows);
    let kind = |_| {
        Some(MeshKind {
            dropped: true,
            ..Default::default()
        })
    };
    let works = next_work(render, kind);
    let mut shaped = shape_all(&works, |mesh| models.get(mesh).cloned());
    for (work, shaped) in works.iter().zip(&mut shaped) {
        if let Some((data, moved)) = &shaped.body {
            render.damaged.retain(|d| d.0 != work.mesh);
            render.bent.retain(|d| d.0 != work.mesh);
            render.damaged.push((work.mesh, 0, Arc::new(data.clone())));
            render.bent.push((work.mesh, Arc::new(moved.clone())));
        }
        for (glass, now) in &shaped.panes {
            let pane = (render.broken_panes.iter_mut()).find(|p| p.glass == *glass);
            match (pane, now) {
                (Some(pane), PaneNow::Rim(rim)) => {
                    (pane.rim, pane.fallen) = (Some(Arc::new(rim.clone())), true);
                }
                (Some(pane), PaneNow::Gone) => pane.fallen = true,
                _ => {}
            }
        }
    }
    shaped
}

fn deepest(m: &MeshData) -> f32 {
    m.positions.iter().map(|p| -p.x).fold(0.0, f32::max)
}

#[test]
fn a_mesh_whose_panes_all_fell_out_bends_no_more_but_its_rim_does() {
    let (mut render, models) = (VehicleRender::default(), [wall(&[0.0])]);
    take(&mut render, &models, &[Blow::Glass(pane(0.5)), falls(0.5)]);
    assert_eq!(render.damaged[0].2.indices, [0, 1, 2]);
    for seed in 1..6 {
        let shaped = take(&mut render, &models, &[dent(0, 0.1, seed)]);
        assert!(shaped[0].body.is_none());
    }
    let rim = render.broken_panes[0].rim.as_ref().unwrap();
    // (with its frame, and as far as that goes)
    let deep = deepest(&rim.data);
    assert!(deep > 0.25 && deep < 0.302, "{deep}");
}

#[test]
fn a_second_blow_on_a_fallen_pane_leaves_the_next_window_alone() {
    let (mut render, models) = (VehicleRender::default(), [wall(&[0.0, 1.05])]);
    take(&mut render, &models, &[Blow::Glass(pane(0.1)), falls(0.1)]);
    let left = render.damaged[0].2.indices.len();
    assert_eq!(left, 6);
    let shaped = take(
        &mut render,
        &models,
        &[dent(0, 0.9, 3), Blow::Glass(pane(0.9))],
    );
    assert!(
        shaped[0]
            .panes
            .iter()
            .any(|(g, now)| *g == pane(0.9) && matches!(now, PaneNow::Gone))
    );
    let bent = render.damaged[0].2.indices.len();
    let shaped = take(&mut render, &models, &[falls(0.9)]);
    assert!(shaped.iter().all(|s| s.body.is_none()));
    assert_eq!(render.damaged[0].2.indices.len(), bent);
    take(&mut render, &models, &[Blow::Glass(pane(1.5)), falls(1.5)]);
    assert_eq!(
        render.damaged[0].2.indices,
        [0, 1, 2],
        "the next one falls by its own blow"
    );
}

#[test]
fn a_panel_a_plugin_straightened_is_dented_afresh() {
    let (mut render, models) = (VehicleRender::default(), [wall(&[0.0])]);
    for seed in 1..4 {
        take(&mut render, &models, &[dent(0, 0.5, seed)]);
    }
    assert!((deepest(&render.damaged[0].2) - 0.3).abs() < 1e-3);
    let works = {
        render.waiting.push_back(dent(0, 0.5, 9));
        next_work(&mut render, |_| Some(MeshKind::default()))
    };
    assert!(works[0].fits(&render));
    render.damaged[0].2 = Arc::new(models[0].clone());
    render.bent.clear();
    assert!(!works[0].fits(&render), "it changed while it was worked on");
    take(&mut render, &models, &[dent(0, 0.5, 9)]);
    let deep = deepest(&render.damaged[0].2);
    assert!(deep > 0.1 && deep < 0.25, "{deep}");
}

#[test]
fn meshes_that_meet_are_cut_alike_when_one_is_too_large() {
    // (the second has the same wall two hundred times over: too many vertices, cut finely)
    let many = wall(&[1.0; 200]);
    let models = [wall(&[0.0]), many];
    let mut render = VehicleRender::default();
    take(&mut render, &models, &[dent(0, 0.9, 1), dent(1, 0.9, 1)]);
    let seam = |mesh: usize| {
        let body = &render.damaged.iter().find(|d| d.0 == mesh).unwrap().2;
        let moved = &render.bent.iter().find(|d| d.0 == mesh).unwrap().1;
        let mut seam: Vec<[u32; 3]> = (body.positions.iter().zip(moved.iter()))
            .filter(|(p, m)| (p.y - m.y - 1.0).abs() < 1e-6)
            .map(|(p, _)| p.to_array().map(f32::to_bits))
            .collect();
        seam.sort_unstable();
        seam.dedup();
        seam
    };
    assert!(seam(0).len() > 4, "{}", seam(0).len());
    assert_eq!(seam(0), seam(1));
}

#[test]
fn what_comes_after_a_repair_waits_for_it() {
    let mut render = VehicleRender::default();
    render.waiting.extend([
        dent(0, 0.5, 1),
        Blow::Mark(BodyMark::Repaired),
        Blow::Glass(pane(0.5)),
    ]);
    let works = next_work(&mut render, |_| Some(MeshKind::default()));
    assert_eq!((works.len(), render.waiting.len()), (1, 2));
    assert!(render.broken_panes.is_empty());
}

#[test]
fn a_scratch_layer_takes_no_more_than_it_keeps() {
    let (mut render, models) = (VehicleRender::default(), [wall(&[0.0])]);
    let scratch = Scratch {
        from: vec3(0.0, 0.2, 0.5),
        to: vec3(0.0, 0.8, 0.5),
        outward: Vec3::X,
        width: 0.04,
        seed: 1,
    };
    let beside = Scratch {
        from: vec3(0.0, 9.0, 0.5),
        to: vec3(0.0, 9.5, 0.5),
        ..scratch
    };
    let marks = [scratch, beside]
        .map(|scratch| omsi_sim::vehicle::VehicleScratch { mesh: 0, scratch })
        .map(|s| Blow::Mark(BodyMark::Scratch(s)));
    let shaped = take(&mut render, &models, &marks);
    let (layer, rubs) = shaped[0].layer.as_ref().unwrap();
    assert_eq!(rubs[..], [Rub::Scratch(scratch)]);
    assert!((0..4).all(|slot| layer.ranges.iter().any(|r| r.2 == slot)));
}

#[test]
fn a_pane_hit_in_two_places_falls_as_one() {
    let (mut render, models) = (VehicleRender::default(), [wall(&[0.0])]);
    let shaped = take(
        &mut render,
        &models,
        &[Blow::Glass(pane(0.1)), Blow::Glass(pane(0.9)), falls(0.9)],
    );
    let now = |y: f32| &shaped[0].panes.iter().find(|p| p.0 == pane(y)).unwrap().1;
    assert!(
        matches!(now(0.1), PaneNow::Rim(_)),
        "the first one's cracks go"
    );
    assert!(matches!(now(0.9), PaneNow::Same));
    assert_eq!(render.damaged[0].2.indices, [0, 1, 2]);
}
