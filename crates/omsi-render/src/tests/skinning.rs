use super::*;

#[test]
fn a_pose_bound_stays_rest_based_and_never_goes_nan() {
    use glam::Affine3A;
    // a body of two bones: the rest and one a quarter of a metre up and turned
    let rest_center = Vec3::new(0.0, 0.0, 1.0);
    let rest_radius = 0.45;
    let mut bones = [Affine3A::IDENTITY; 2];
    bones[1] = Affine3A::from_mat4(
        Mat4::from_rotation_z(0.4) * Mat4::from_translation(Vec3::new(0.0, 0.05, 0.35)),
    );
    let (c, r) = crate::resources::posed_bounds(rest_center, rest_radius, &bones);
    assert!(c.is_finite() && r.is_finite());
    // one pose's box cannot hold a person in more than a couple of metres
    assert!(r < 3.0, "a pose's bound is {r} m");
    // and posing again (as every frame does) gives the same bound: it is built from the
    // rest sphere, not from the pose before it (fed its own result the radius grew by √3
    // a pose, into `inf` and then `NaN`, and people blinked in and out of the picture)
    let (c2, r2) = crate::resources::posed_bounds(rest_center, rest_radius, &bones);
    assert_eq!((c, r), (c2, r2));
    assert!(r2 < 3.0, "a repeated pose's bound is {r2} m");
    // bones that make no sense leave the rest sphere, never a `NaN` one
    let broken = [Affine3A::from_mat4(Mat4::from_scale(Vec3::splat(
        f32::INFINITY,
    )))];
    let (c3, r3) = crate::resources::posed_bounds(rest_center, rest_radius, &broken);
    assert!(
        c3.is_finite() && r3.is_finite(),
        "a broken pose gave {c3:?} r {r3}"
    );
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn gpu_skinning_draws_the_cpu_pose() {
    use glam::Affine3A;
    let adapter = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut renderer = pollster::block_on(Renderer::new_with(
        &adapter,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            shadow_size: 1024,
            ..Default::default()
        },
    ))
    .expect("test renderer");
    let mut scene = renderer.new_scene();
    let material = renderer.add_material(
        &mut scene,
        None,
        AlphaMode::Opaque,
        [1.0, 0.2, 0.2, 1.0],
        true,
    );
    let data = MeshData {
        positions: vec![
            Vec3::new(-1.0, -1.0, 0.0),
            Vec3::new(1.0, -1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        ],
        normals: vec![Vec3::Z; 3],
        uvs: vec![glam::Vec2::ZERO, glam::Vec2::X, glam::Vec2::Y],
        indices: vec![0, 1, 2],
        ranges: vec![(0, 3, 0)],
        ..Default::default()
    };
    let mesh = renderer.add_mesh(&mut scene, &data);
    renderer.add_instance(
        &mut scene,
        mesh,
        DVec3::ZERO,
        Mat4::IDENTITY,
        vec![material],
    );
    let camera = Camera {
        position: DVec3::new(0.0, -0.105, 6.0),
        yaw: 0.0,
        pitch: -89.0,
        roll: 0.0,
        fov_deg: 90.0,
        near: 0.1,
        far: 100.0,
    };
    let lighting = Lighting {
        enhanced: true,
        shadows: false,
        fog_density: 0.0,
        ..Default::default()
    };
    // two bones: the rest and one turned 90 degrees about z and lifted
    let mut bones = [Affine3A::IDENTITY; 2];
    bones[1] = Affine3A::from_mat4(
        Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2)
            * Mat4::from_translation(Vec3::new(0.3, 0.0, 0.2)),
    );
    let influences = [
        SkinVertex {
            bones: [0, 1, 0, 0],
            weights: [0.3, 0.7, 0.0, 0.0],
        },
        SkinVertex {
            bones: [0, 1, 0, 0],
            weights: [0.3, 0.7, 0.0, 0.0],
        },
        SkinVertex {
            bones: [0, 0, 1, 0],
            weights: [1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0, 0.0],
        },
    ];
    // the CPU's skinning (`omsi_sim::human::skin`'s arithmetic)
    let skin_cpu = |vertex: usize, inf: &SkinVertex| {
        let p = glam::Vec3A::from(data.positions[vertex]);
        let (mut m, mut t) = (glam::Mat3A::ZERO, glam::Vec3A::ZERO);
        for k in 0..4 {
            let b = &bones[inf.bones[k] as usize];
            m += b.matrix3 * inf.weights[k];
            t += b.translation * inf.weights[k];
        }
        let n = glam::Vec3A::from(data.normals[0]);
        ((m * p + t).into(), (m * n).normalize_or_zero().into())
    };
    let pose: Vec<Vec3> = influences
        .iter()
        .enumerate()
        .map(|(v, i)| skin_cpu(v, i).0)
        .collect();
    let normals: Vec<Vec3> = influences
        .iter()
        .enumerate()
        .map(|(v, i)| skin_cpu(v, i).1)
        .collect();
    renderer.update_mesh(&mut scene, mesh, &pose, &normals, &data.uvs);
    let cpu = renderer
        .render_to_image(&mut scene, 64, 64, &camera, &lighting)
        .unwrap();
    assert!(
        renderer.set_mesh_skin(&mut scene, mesh, &data, &influences),
        "the mesh can be skinned on the GPU"
    );
    assert!(
        renderer.pose_skinned_mesh(&mut scene, mesh, &bones, bones.len()),
        "the pose is dispatched"
    );
    let gpu = renderer
        .render_to_image(&mut scene, 64, 64, &camera, &lighting)
        .unwrap();
    let posed = renderer.skinned_pose(&scene, mesh);
    for (i, p) in pose.iter().enumerate() {
        let got = Vec3::new(posed[i * 8], posed[i * 8 + 1], posed[i * 8 + 2]);
        assert!(
            (got - *p).length() < 1e-4,
            "vertex {i}: GPU {got:?}, CPU {p:?}"
        );
    }
    let delta = cpu
        .iter()
        .zip(&gpu)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap();
    assert!(
        delta <= 2,
        "the GPU's pose differs from the CPU's by {delta}"
    );
}

/// A triangle with one material range: enough to skin and to draw.
fn triangle() -> MeshData {
    MeshData {
        positions: vec![
            Vec3::new(-1.0, -1.0, 0.0),
            Vec3::new(1.0, -1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        ],
        normals: vec![Vec3::Z; 3],
        uvs: vec![glam::Vec2::ZERO, glam::Vec2::X, glam::Vec2::Y],
        indices: vec![0, 1, 2],
        ranges: vec![(0, 3, 0)],
        ..Default::default()
    }
}

fn triangle_influences() -> [SkinVertex; 3] {
    [
        SkinVertex {
            bones: [0, 1, 0, 0],
            weights: [0.3, 0.7, 0.0, 0.0],
        },
        SkinVertex {
            bones: [0, 1, 0, 0],
            weights: [0.3, 0.7, 0.0, 0.0],
        },
        SkinVertex {
            bones: [0, 0, 1, 0],
            weights: [1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0, 0.0],
        },
    ]
}

fn two_bones() -> [glam::Affine3A; 2] {
    let mut bones = [glam::Affine3A::IDENTITY; 2];
    bones[1] = glam::Affine3A::from_mat4(
        Mat4::from_rotation_z(0.4) * Mat4::from_translation(Vec3::new(0.3, 0.0, 0.2)),
    );
    bones
}

fn noop_renderer() -> Renderer {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::NOOP;
    desc.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
    pollster::block_on(Renderer::new_with(
        &wgpu::Instance::new(desc),
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ..Default::default()
        },
    ))
    .expect("noop renderer")
}

#[test]
fn a_cpu_fallback_cancels_every_queued_skin_of_a_partial_gpu_attempt() {
    let renderer = noop_renderer();
    let mut scene = renderer.new_scene();
    let a = renderer.add_mesh(&mut scene, &triangle());
    let b = renderer.add_mesh(&mut scene, &triangle());
    let data = triangle();
    // (the first meshes were skinned, then a later mesh failed: the fallback updates all)
    renderer.pending_skin.borrow_mut().extend([a, b]);
    renderer.update_mesh(&mut scene, a, &data.positions, &data.normals, &data.uvs);
    renderer.update_mesh(&mut scene, b, &data.positions, &data.normals, &data.uvs);
    assert!(
        renderer.pending_skin.borrow().is_empty(),
        "a CPU pose must cancel the queued compute for its mesh"
    );
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_cpu_pose_after_a_gpu_pose_keeps_the_cpu_vertices() {
    let adapter = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let renderer = pollster::block_on(Renderer::new_with(
        &adapter,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            shadow_size: 1024,
            ..Default::default()
        },
    ))
    .expect("test renderer");
    let mut scene = renderer.new_scene();
    let data = triangle();
    let mesh = renderer.add_mesh(&mut scene, &data);
    let influences = triangle_influences();
    assert!(renderer.set_mesh_skin(&mut scene, mesh, &data, &influences));
    assert!(renderer.pose_skinned_mesh(&mut scene, mesh, &two_bones(), 2));
    let cpu_positions = vec![
        Vec3::new(1.0, 2.0, 3.0),
        Vec3::new(4.0, 5.0, 6.0),
        Vec3::new(7.0, 8.0, 9.0),
    ];
    renderer.update_mesh(&mut scene, mesh, &cpu_positions, &data.normals, &data.uvs);
    assert!(
        renderer.pending_skin.borrow().is_empty(),
        "the CPU fallback cancels the GPU dispatch"
    );
    let mut encoder = renderer.device.create_command_encoder(&Default::default());
    renderer.flush_pending_meshes(&scene, &mut encoder);
    renderer.queue.submit([encoder.finish()]);
    let posed = renderer.skinned_pose(&scene, mesh);
    for (i, p) in cpu_positions.iter().enumerate() {
        let got = Vec3::new(posed[i * 8], posed[i * 8 + 1], posed[i * 8 + 2]);
        assert!(
            (got - *p).length() < 1e-6,
            "vertex {i}: the GPU kept {got:?} over the CPU pose {p:?}"
        );
    }
}

#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_partial_gpu_failure_does_not_overwrite_the_cpu_fallback() {
    let adapter = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let renderer = pollster::block_on(Renderer::new_with(
        &adapter,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            shadow_size: 1024,
            ..Default::default()
        },
    ))
    .expect("test renderer");
    let mut scene = renderer.new_scene();
    let data = triangle();
    let a = renderer.add_mesh(&mut scene, &data);
    let b = renderer.add_mesh(&mut scene, &data);
    let influences = triangle_influences();
    assert!(renderer.set_mesh_skin(&mut scene, a, &data, &influences));
    assert!(renderer.pose_skinned_mesh(&mut scene, a, &two_bones(), 2));
    // (the second mesh cannot be skinned: one influence for three vertices)
    assert!(!renderer.set_mesh_skin(&mut scene, b, &data, &influences[..1]));
    let cpu_positions = vec![
        Vec3::new(1.0, 2.0, 3.0),
        Vec3::new(4.0, 5.0, 6.0),
        Vec3::new(7.0, 8.0, 9.0),
    ];
    renderer.update_mesh(&mut scene, a, &cpu_positions, &data.normals, &data.uvs);
    renderer.update_mesh(&mut scene, b, &cpu_positions, &data.normals, &data.uvs);
    assert!(
        renderer.pending_skin.borrow().is_empty(),
        "the partial fallback cancels the queued skin"
    );
    let mut encoder = renderer.device.create_command_encoder(&Default::default());
    renderer.flush_pending_meshes(&scene, &mut encoder);
    renderer.queue.submit([encoder.finish()]);
    let posed = renderer.skinned_pose(&scene, a);
    for (i, p) in cpu_positions.iter().enumerate() {
        let got = Vec3::new(posed[i * 8], posed[i * 8 + 1], posed[i * 8 + 2]);
        assert!(
            (got - *p).length() < 1e-6,
            "vertex {i}: the stale compute kept {got:?} over the CPU pose {p:?}"
        );
    }
}
