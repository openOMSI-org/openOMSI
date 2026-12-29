use super::*;

#[test]
fn pipeline_codes_cover_the_table() {
    // every kind x culling x depth bias has its own code, and the shadings without the PBR
    // and glass code (but for the depth-only surface kind) come with and without the road dirt;
    // the opaque ones sort before the blended ones
    let mut seen = std::collections::HashSet::new();
    for kind in 0..PIPE_KINDS {
        for no_pbr in [false, true] {
            if no_pbr && kind == PIPE_SURFACE_DEPTH {
                continue;
            }
            for dirt in [true, false] {
                if !dirt && !no_pbr {
                    continue;
                }
                for cull in [false, true] {
                    for surface in [false, true] {
                        let code = pipe_code(kind, no_pbr, dirt, cull, surface);
                        assert!((code as usize) < PIPE_KINDS as usize * 16);
                        assert!(seen.insert(code));
                        assert_eq!(pipe_kind(code), kind);
                        assert_eq!(code < PIPE_BLEND * 16, kind < PIPE_BLEND);
                    }
                }
            }
        }
    }
    assert_eq!(seen.len(), 5 * 12 + 4);
    assert_eq!(
        pipe_code(PIPE_OPAQUE, true, false, false, false),
        PIPE_PLAIN
    );
    assert!(
        pipe_code(PIPE_ALPHA_TEST, true, true, true, true)
            < pipe_code(PIPE_BLEND_NO_WRITE, false, true, false, false)
    );
}

#[test]
fn slots_without_their_own_shader_have_a_compiled_twin() {
    for plain in [false, true] {
        let mut compiled = 0;
        for i in 0..crate::pipelines::scene::SceneBase::PIPELINES {
            compiled += crate::pipelines::scene::SceneBase::compiled_at(i, plain) as usize;
            assert!(crate::pipelines::scene::SceneBase::compiled_at(
                crate::pipelines::scene::SceneBase::twin_of(i),
                plain
            ));
        }
        assert_eq!(compiled, if plain { 64 } else { 24 });
    }
}

#[test]
fn only_plain_draws_out_of_the_dirts_reach_leave_out_the_dirt() {
    for (plain, soiled, dirt) in [
        (false, false, true),
        (true, false, false),
        (true, true, true),
    ] {
        assert_eq!(dirt_draw(plain, soiled), dirt);
    }
}

#[test]
fn material_order_estimate_preserves_run_boundaries() {
    // Sorted opaque runs, duplicates, a transparent barrier and a new run.
    let batch = |pipe, material| Batch {
        pipe,
        mesh: 0,
        first: 0,
        count: 3,
        material,
        instances: 0..1,
    };
    let a = [
        batch(0, 2),
        batch(0, 1),
        batch(2, 2),
        batch(2, 2),
        batch(16, 3),
        batch(32, 4),
        batch(0, 3),
        batch(2, 1),
        batch(2, 3),
    ];
    let expected = [
        a[1].clone(),
        a[0].clone(),
        a[2].clone(),
        a[3].clone(),
        a[4].clone(),
        a[5].clone(),
        a[7].clone(),
        a[6].clone(),
        a[8].clone(),
    ];
    assert_eq!(state_changes_by_material(&a), state_changes(&[&expected]));
    assert_eq!(state_changes_by_material(&[]), (0, 0));
}

#[test]
fn only_rich_blended_draws_take_the_dry_panes_slot_and_only_while_dry() {
    assert_eq!(panes_dry(0.0, [0.0; 4]), [true; 2]);
    // (the rain on the player's own panes is on their films)
    assert_eq!(panes_dry(0.01, [0.0; 4]), [true, false]);
    assert_eq!(panes_dry(0.0, [0.0, 0.002, 0.0, 0.0]), [false; 2]);
    let rich_blend = pipe_code(PIPE_BLEND, false, true, true, false);
    let plain_blend = pipe_code(PIPE_BLEND, true, true, true, false);
    let rich_opaque = pipe_code(PIPE_OPAQUE, false, true, true, false);
    assert_eq!(
        [rich_blend, plain_blend, rich_opaque].map(dry_glass),
        [rich_blend & !PIPE_DIRT, plain_blend, rich_opaque]
    );
    assert!(dry_glass_slot(dry_glass(rich_blend)));
    // a slot `pipe_code` never gives
    for kind in 0..PIPE_KINDS {
        for no_pbr in [false, true] {
            for dirt in [true, false] {
                if (no_pbr && kind == PIPE_SURFACE_DEPTH) || (!dirt && !no_pbr) {
                    continue;
                }
                let pipe = pipe_code(kind, no_pbr, dirt, true, true);
                assert!(!dry_glass_slot(pipe) && !rain_free_slot(pipe));
            }
        }
    }
}

/// The launcher's preview compiles what its picture takes (`RenderOptions::on_demand`): making
/// all of the game's pipelines for one bus took minutes and gigabytes.
#[test]
fn a_picture_on_demand_makes_only_the_pipelines_it_takes() {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::NOOP;
    descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
    let instance = wgpu::Instance::new(descriptor);
    let renderer = |on_demand| {
        pollster::block_on(Renderer::new_with(
            &instance,
            None,
            Some(wgpu::TextureFormat::Rgba8UnormSrgb),
            RenderOptions {
                msaa: 1,
                preview_only: true,
                no_enhanced: true,
                on_demand,
                ..Default::default()
            },
        ))
        .unwrap()
    };
    let made = |r: &Renderer| {
        let p = &r.pass;
        let all = p.pipelines.iter().chain(&p.rain_pipelines);
        let others = [&p.corona_pipeline, &p.smoke_pipeline, &p.sky_pipeline];
        (
            all.filter(|p| p.is_made()).count(),
            others.into_iter().filter(|p| p.is_made()).count(),
        )
    };
    let game = renderer(false);
    assert_eq!(made(&game), (2 * pipelines::scene::SceneBase::PIPELINES, 3));
    let mut preview = renderer(true);
    // (the one a driver is tried with, in its slot and those that share it)
    let (first, others) = made(&preview);
    assert!((1..=4).contains(&first) && others == 0, "{first}, {others}");
    let mut scene = preview.new_scene();
    let camera = Camera {
        position: DVec3::new(0.0, -35.0, 30.0),
        yaw: 0.0,
        pitch: -40.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.1,
        far: 1000.0,
    };
    preview
        .render_to_image(&mut scene, 16, 16, &camera, &Lighting::default())
        .unwrap();
    assert!(made(&preview).0 <= first);
}
