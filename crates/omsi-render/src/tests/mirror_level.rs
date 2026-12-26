use super::*;

const GREYS: [u8; 5] = [30, 60, 120, 200, 235];

/// `GREYS` as pictures on mirrors side by side, their materials half grey.
fn mirrors(r: &Renderer, scene: &mut Scene) {
    let mut encoder = r.device.create_command_encoder(&Default::default());
    for (k, grey) in GREYS.into_iter().enumerate() {
        let picture = r.add_render_texture(scene, 4, 4);
        let grey = ((grey as f64 / 255.0 + 0.055) / 1.055).powf(2.4);
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &scene.textures[picture].view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: grey,
                        g: grey,
                        b: grey,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let colour = [0.5, 0.5, 0.5, 1.0];
        let glass = r.add_material(scene, Some(picture), AlphaMode::Opaque, colour, true);
        let x = k as f32 * 2.0 - 5.0;
        let mesh = r.add_mesh(
            scene,
            &MeshData {
                positions: vec![
                    Vec3::new(x, 5.0, -5.0),
                    Vec3::new(x + 2.0, 5.0, -5.0),
                    Vec3::new(x + 2.0, 5.0, 5.0),
                    Vec3::new(x, 5.0, 5.0),
                ],
                normals: vec![-Vec3::Y; 4],
                uvs: vec![glam::Vec2::ZERO; 4],
                ranges: vec![(0, 6, 0)],
                indices: vec![0, 1, 2, 0, 2, 3],
                one_sided: false,
            },
        );
        r.add_instance(scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![glass]);
    }
    r.queue.submit([encoder.finish()]);
}

/// A mirror's glass shows its picture as it was drawn, by day, at dusk and at night, dark and
/// bright, whatever the metering, the player's brightness and the glass's own grey are.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_mirror_shows_its_picture_as_it_was_drawn() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut r = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: false,
            fxaa: false,
            shadow_size: 1024,
            render_scale: 1.0,
            ..Default::default()
        },
    ))
    .expect("test renderer");
    let mut scene = r.new_scene();
    mirrors(&r, &mut scene);
    let camera = Camera {
        position: DVec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 90.0,
        near: 0.1,
        far: 100.0,
    };
    let mut off = Vec::new();
    for (sun_up, brightness) in [(0.8f32, 1.0), (-0.08, 1.0), (-0.5, 1.0), (-0.5, 1.5)] {
        let lighting = Lighting {
            enhanced: true,
            brightness,
            tone_mapping: 1.0,
            shadows: false,
            fog_density: 0.0,
            night: if sun_up < 0.0 { 1.0 } else { 0.0 },
            sun_dir: Vec3::new(0.0, 1.0, sun_up).normalize(),
            ..Default::default()
        };
        let mut rgba = Vec::new();
        // (the metering's correction reaches the glass some frames after it is taken)
        for _ in 0..20 {
            rgba = r
                .render_to_image(&mut scene, 100, 100, &camera, &lighting)
                .unwrap();
        }
        for (k, grey) in GREYS.into_iter().enumerate() {
            let shown = rgba[(50 * 100 + 10 + k * 20) * 4 + 1];
            println!("sun {sun_up} brightness {brightness}: {grey} shows as {shown}");
            if (shown as f32 - grey as f32).abs() > 4.0 + 0.06 * grey as f32 {
                off.push((sun_up, brightness, grey, shown));
            }
        }
    }
    assert!(off.is_empty(), "{off:?}");
}
