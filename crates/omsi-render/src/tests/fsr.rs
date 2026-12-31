use super::*;

/// A road with thin red rails on it seen from the cab: fine lines and hard edges, what an
/// upscaler shows its difference on.
fn rails_scene(renderer: &mut Renderer) -> Scene {
    let mut scene = renderer.new_scene();
    let strip = |half: f32, z: f32, stations: usize| {
        let mut m = MeshData {
            ranges: vec![(0, 6 * stations as u32, 0)],
            ..Default::default()
        };
        for i in 0..=stations {
            let y = 2.0 + 30.0 * i as f32 / stations as f32;
            m.positions
                .extend([Vec3::new(-half, y, z), Vec3::new(half, y, z)]);
            m.normals.extend([Vec3::Z; 2]);
            m.uvs.extend([glam::Vec2::ZERO; 2]);
        }
        for i in 0..stations as u32 {
            let a = 2 * i;
            m.indices.extend([a, a + 1, a + 2, a + 1, a + 3, a + 2]);
        }
        m
    };
    let road = renderer.add_mesh(&mut scene, &strip(3.0, 0.0, 1));
    let rails = renderer.add_mesh(&mut scene, &strip(0.15, 0.001, 10));
    let grey = renderer.add_material(
        &mut scene,
        None,
        AlphaMode::Opaque,
        [0.3, 0.3, 0.3, 1.0],
        true,
    );
    let red = renderer.add_material(
        &mut scene,
        None,
        AlphaMode::Opaque,
        [1.0, 0.0, 0.0, 1.0],
        true,
    );
    for (mesh, mat) in [(road, grey), (rails, red)] {
        let i =
            renderer.add_surface_instance(&mut scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![mat]);
        scene.instances[i].render_phase = RenderPhase::Spline;
    }
    scene
}

fn renderer(render_scale: f32, fsr1: bool) -> Renderer {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa: 1,
            ssao: false,
            shadow_size: 1024,
            fxaa: false,
            render_scale,
            fsr1,
            ..Default::default()
        },
    ))
    .expect("test renderer")
}

fn camera() -> Camera {
    Camera {
        position: DVec3::new(0.0, 0.0, 2.5),
        yaw: 0.0,
        pitch: -15.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.1,
        far: 200.0,
    }
}

/// How far apart two pictures are, on average per channel.
fn difference(a: &[u8], b: &[u8]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (*x as f64 - *y as f64).abs())
        .sum::<f64>()
        / a.len() as f64
}

/// FSR 1 turned on while the game runs (the menu's way): it is built then, upscales the
/// picture - close to the standard upscaler's, not the same - and turned off again gives
/// the standard picture back.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn fsr1_turned_on_while_running_upscales_the_picture() {
    let (w, h) = (192, 128);
    let mut r = renderer(0.5, false);
    let mut scene = rails_scene(&mut r);
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        ..Default::default()
    };
    assert!(!r.fsr_active(w, h));
    let standard = r
        .render_to_image(&mut scene, w, h, &camera(), &lighting)
        .unwrap();
    assert!(r.set_upscaler(true, 0.3, 0.5), "FSR 1 built");
    assert!(r.fsr_active(w, h));
    let fsr = r
        .render_to_image(&mut scene, w, h, &camera(), &lighting)
        .unwrap();
    let d = difference(&standard, &fsr);
    assert!(
        d > 0.05 && d < 12.0,
        "FSR 1's picture differs from the standard one a little: {d}"
    );
    // the rails are still red in it
    let reds = fsr
        .chunks(4)
        .filter(|p| p[0] > 120 && p[1] < 60 && p[2] < 60)
        .count();
    assert!(reds > 50, "{reds} red pixels");
    assert!(r.set_upscaler(false, 0.3, 0.5));
    assert!(!r.fsr_active(w, h));
    assert!(
        r.scale.fsr_target.borrow().is_empty(),
        "turning FSR off releases its intermediate"
    );
    let again = r
        .render_to_image(&mut scene, w, h, &camera(), &lighting)
        .unwrap();
    assert!(
        difference(&standard, &again) < 0.01,
        "the standard picture back"
    );
}

/// FSR 1 asked for at the start, and the automatic render scale (0): at full size nothing
/// is upscaled, so FSR stays out of the way; the governor's smaller step goes through it.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn fsr1_follows_the_automatic_render_scale() {
    let (w, h) = (192, 128);
    let mut r = renderer(0.0, true);
    assert!(!r.fsr_active(w, h), "full size: nothing to upscale");
    r.set_dynamic_scale(0.7);
    assert!(
        r.fsr_active(w, h),
        "the governor's step is upscaled by FSR 1"
    );
    let mut scene = rails_scene(&mut r);
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        ..Default::default()
    };
    let picture = r
        .render_to_image(&mut scene, w, h, &camera(), &lighting)
        .unwrap();
    assert!(
        picture
            .chunks(4)
            .filter(|p| p[0] > 120 && p[1] < 60)
            .count()
            > 50
    );
}

/// The three panels of a triple screen each go through FSR 1, as the window does.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn fsr1_upscales_each_triple_screen_panel() {
    let (w, h) = (288, 96);
    let rig = TripleScreen {
        enabled: true,
        ..Default::default()
    };
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        ..Default::default()
    };
    let mut standard = renderer(0.5, false);
    let mut scene = rails_scene(&mut standard);
    let a = standard
        .render_triple_to_image(&mut scene, w, h, &camera(), &lighting, &rig)
        .unwrap();
    let mut fsr = renderer(0.5, true);
    let mut scene = rails_scene(&mut fsr);
    let b = fsr
        .render_triple_to_image(&mut scene, w, h, &camera(), &lighting, &rig)
        .unwrap();
    // (the centre panel looks down the road: its rails are there in both)
    let reds = |img: &[u8]| {
        (0..h as usize)
            .flat_map(|y| (w as usize / 3..2 * w as usize / 3).map(move |x| (y, x)))
            .filter(|&(y, x)| {
                let p = &img[(y * w as usize + x) * 4..];
                p[0] > 120 && p[1] < 60
            })
            .count()
    };
    assert!(reds(&a) > 20 && reds(&b) > 20, "{} {}", reds(&a), reds(&b));
    let d = difference(&a, &b);
    assert!(d > 0.05 && d < 12.0, "the panels went through FSR 1: {d}");
}

/// A triple screen turned on in the menu while an upscaler runs: the panels are not the
/// upscaler's picture, and are drawn at their own size until the game starts anew without it.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_triple_screen_turned_on_with_an_upscaler_is_not_drawn_at_its_size() {
    let (w, h) = (288, 96);
    let rig = TripleScreen {
        enabled: true,
        ..Default::default()
    };
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        ..Default::default()
    };
    let mut plain = renderer(1.0, false);
    let mut scene = rails_scene(&mut plain);
    let a = plain
        .render_triple_to_image(&mut scene, w, h, &camera(), &lighting, &rig)
        .unwrap();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let temporal = Some(Temporal {
        upscaler: UPSCALER,
        quality: TemporalQuality::Performance,
    });
    let options = RenderOptions {
        msaa: 1,
        ssao: false,
        shadow_size: 1024,
        fxaa: false,
        render_scale: 1.0,
        temporal,
        ..Default::default()
    };
    let mut upscaled = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        options,
    ))
    .expect("test renderer");
    let mut scene = rails_scene(&mut upscaled);
    let b = upscaled
        .render_triple_to_image(&mut scene, w, h, &camera(), &lighting, &rig)
        .unwrap();
    let d = difference(&a, &b);
    assert!(d < 0.05, "the panels were drawn smaller and stretched: {d}");
}

/// The temporal upscaler these tests ask for: Apple's on a Mac, which has no other, AMD's elsewhere.
const UPSCALER: TemporalUpscaler = if cfg!(target_os = "macos") {
    TemporalUpscaler::MetalFx
} else {
    TemporalUpscaler::Fsr3
};

fn upscaled_renderer() -> Renderer {
    upscaled_renderer_at(1.0)
}

fn upscaled_renderer_at(render_scale: f32) -> Renderer {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let temporal = Some(Temporal {
        upscaler: UPSCALER,
        quality: TemporalQuality::Performance,
    });
    let options = RenderOptions {
        msaa: 4,
        ssao: false,
        shadow_size: 1024,
        fxaa: false,
        render_scale,
        temporal,
        ..Default::default()
    };
    pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        options,
    ))
    .expect("test renderer")
}

/// A photo is no upscaler's picture: it is drawn at its own size, and the upscaler neither starts
/// for it nor fails for the session because of it. The saved render scale, whose row is hidden
/// while an upscaler is chosen, does not make it smaller either.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_photo_does_not_go_through_the_upscaler() {
    let (w, h) = (192, 128);
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        ..Default::default()
    };
    let mut plain = renderer(1.0, false);
    let mut scene = rails_scene(&mut plain);
    let a = plain
        .render_to_image(&mut scene, w, h, &camera(), &lighting)
        .unwrap();
    let mut upscaled = upscaled_renderer_at(0.5);
    if upscaled.options.temporal.is_none() {
        return; // Without an upscaler the player's own render scale counts.
    }
    let mut scene = rails_scene(&mut upscaled);
    let b = upscaled
        .render_to_image(&mut scene, w, h, &camera(), &lighting)
        .unwrap();
    assert!(!upscaled.temporal_failed && upscaled.temporal.is_none());
    let d = difference(&a, &b);
    assert!(d < 0.05, "the photo was drawn smaller and stretched: {d}");
}

/// An upscaler whose DLLs cannot be loaded gives the picture back to the player's MSAA, and a
/// rebuild while one is asked for keeps it off (the test's folder has no vendor DLLs).
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn the_msaa_comes_back_only_when_the_upscaler_gives_up() {
    let (w, h) = (192, 128);
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        ..Default::default()
    };
    let mut r = upscaled_renderer();
    if r.options.temporal.is_none() {
        return;
    }
    assert_eq!((r.options.msaa, r.options.msaa_fallback), (1, 4));
    let mut scene = rails_scene(&mut r);
    let options = RenderOptions {
        msaa: 4,
        shadow_size: 512,
        ..r.options
    };
    assert!(r.rebuild_with(&mut scene, options));
    assert_eq!(
        (
            r.options.msaa,
            r.options.msaa_fallback,
            r.options.shadow_size
        ),
        (1, 4, 512)
    );
    let tex = r.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = tex.create_view(&Default::default());
    for _ in 0..2 {
        r.render_window(&mut scene, &view, w, h, &camera(), &lighting);
    }
    if r.temporal.is_some() {
        return;
    }
    assert!(r.options.temporal.is_none());
    assert_eq!(r.options.msaa, 4);
}

/// A rebuild without an upscaler lets the running one go, instead of keeping its context and
/// textures for a renderer that will never take them. Needs AMD's DLLs beside the test binary.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_rebuild_without_the_upscaler_frees_it() {
    let (w, h) = (192, 128);
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        ..Default::default()
    };
    let mut r = upscaled_renderer();
    let mut scene = rails_scene(&mut r);
    let tex = r.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = tex.create_view(&Default::default());
    r.render_window(&mut scene, &view, w, h, &camera(), &lighting);
    if r.temporal.is_none() {
        return;
    }
    let shadows = RenderOptions {
        shadow_size: 512,
        ..r.options
    };
    assert!(r.rebuild_with(&mut scene, shadows));
    assert!(r.temporal_kept.is_some());
    r.render_window(&mut scene, &view, w, h, &camera(), &lighting);
    assert!(r.temporal.is_some() && r.temporal_kept.is_none());
    assert!(r.rebuild_with(
        &mut scene,
        RenderOptions {
            temporal: None,
            ..r.options
        }
    ));
    assert!(r.temporal_kept.is_none() && r.temporal.is_none());
}

/// VR with FSR 1: the headset image is full-sized, each eye is drawn at the eye resolution
/// and FSR 1 scales it up to the image; without FSR 1 the image itself is that small, as
/// before.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn a_vr_eye_with_fsr1_is_drawn_smaller_and_scaled_up() {
    let (w, h) = (192, 128);
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        ..Default::default()
    };
    let cam = camera();
    let projection = Mat4::perspective_rh(
        cam.fov_deg.to_radians(),
        w as f32 / h as f32,
        cam.far,
        cam.near,
    );
    let eye = |r: &mut Renderer| {
        let mut scene = rails_scene(r);
        let texture = r.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("test eye"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: r.format(),
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        r.render_xr_eye(
            &mut scene,
            &texture.create_view(&Default::default()),
            w,
            h,
            &cam,
            &lighting,
            projection,
            false,
        );
        r.read_texture(&texture, wgpu::TextureAspect::All).unwrap()
    };
    let mut plain = renderer(1.0, false);
    assert_eq!(
        plain.start_xr(0.65),
        0.65,
        "without FSR 1 the headset image is the eye resolution"
    );
    let full = eye(&mut plain);
    let mut fsr = renderer(1.0, true);
    assert_eq!(
        fsr.start_xr(0.65),
        1.0,
        "with FSR 1 the headset image is full-sized"
    );
    assert_eq!(fsr.xr_fsr_scale(), Some(0.65));
    let scaled = eye(&mut fsr);
    assert!(
        scaled.chunks(4).filter(|p| p[0] > 120 && p[1] < 60).count() > 50,
        "the rails in the eye's picture"
    );
    let d = difference(&full, &scaled);
    assert!(
        d > 0.05 && d < 12.0,
        "drawn at 65 % and scaled up by FSR 1: {d}"
    );
    // FSR 1 turned off later: the eye stays small, scaled up by the standard upscaler
    assert!(fsr.set_upscaler(false, 0.3, 1.0));
    assert_eq!(fsr.xr_fsr_scale(), Some(0.65));
    let standard = eye(&mut fsr);
    assert!(difference(&scaled, &standard) > 0.05);
}

/// At sharpness 0 RCAS would give its input back: EASU draws the picture itself, without
/// the intermediate, and the picture is the one RCAS barely sharpening gives.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn fsr1_without_sharpening_skips_rcas() {
    let (w, h) = (192, 128);
    let mut r = renderer(0.5, true);
    let mut scene = rails_scene(&mut r);
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        ..Default::default()
    };
    assert!(r.set_upscaler(true, 0.0, 0.5));
    let unsharpened = r
        .render_to_image(&mut scene, w, h, &camera(), &lighting)
        .unwrap();
    assert!(
        r.scale.fsr_target.borrow().is_empty(),
        "no intermediate without RCAS"
    );
    assert!(
        unsharpened
            .chunks(4)
            .filter(|p| p[0] > 120 && p[1] < 60)
            .count()
            > 50,
        "the rails upscaled"
    );
    assert!(r.set_upscaler(true, 1e-6, 0.5));
    let barely = r
        .render_to_image(&mut scene, w, h, &camera(), &lighting)
        .unwrap();
    assert_eq!(
        r.scale.fsr_target.borrow().len(),
        1,
        "RCAS ran through the intermediate"
    );
    let d = difference(&unsharpened, &barely);
    assert!(d < 0.5, "the same picture, one 8-bit step aside: {d}");
    assert!(r.set_upscaler(true, 1.0, 0.5));
    let sharp = r
        .render_to_image(&mut scene, w, h, &camera(), &lighting)
        .unwrap();
    assert!(
        difference(&unsharpened, &sharp) > d,
        "sharpening still changes it"
    );
    assert!(r.set_upscaler(true, 0.0, 0.5));
    assert!(
        r.scale.fsr_target.borrow().is_empty(),
        "zero sharpness releases the old intermediate"
    );
    let zero_again = r
        .render_to_image(&mut scene, w, h, &camera(), &lighting)
        .unwrap();
    assert!(
        difference(&unsharpened, &zero_again) < 0.01,
        "EASU still draws after releasing RCAS"
    );
    assert!(r.set_upscaler(true, 1.0, 0.5));
    let sharp_again = r
        .render_to_image(&mut scene, w, h, &camera(), &lighting)
        .unwrap();
    assert_eq!(
        r.scale.fsr_target.borrow().len(),
        1,
        "RCAS recreates its intermediate"
    );
    assert!(
        difference(&sharp, &sharp_again) < 0.01,
        "sharpening survives recreation"
    );
}

/// The FSR sharpening slider's whole range reaches RCAS: 100 % sharpens more than 80 %
/// (the standard upscaler's limit, which RCAS used to be held at too).
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn fsr1_sharpening_uses_the_whole_slider() {
    let (w, h) = (192, 128);
    let mut r = renderer(0.5, true);
    let mut scene = rails_scene(&mut r);
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        ..Default::default()
    };
    let shot = |r: &mut Renderer, scene: &mut Scene, sharpness: f32| {
        assert!(r.set_upscaler(true, sharpness, 0.5));
        r.render_to_image(scene, w, h, &camera(), &lighting)
            .unwrap()
    };
    let (at80, at100, again80) = (
        shot(&mut r, &mut scene, 0.8),
        shot(&mut r, &mut scene, 1.0),
        shot(&mut r, &mut scene, 0.8),
    );
    assert!(
        difference(&at80, &again80) < 0.01,
        "the same picture for the same setting"
    );
    assert!(
        difference(&at80, &at100) > 0.01,
        "100 % is not held at 80 %: {}",
        difference(&at80, &at100)
    );
}

/// The sharpening slider's whole range onto 0..0.8 of RCAS's lobe: 100 % is the strongest that
/// looked clean (AMD's 1.0 grained the gauges), the ends hold and nothing goes past them.
#[test]
fn fsr1_sharpening_slider_maps_onto_the_clean_range() {
    assert_eq!(crate::fsr1_rcas_strength(0.0), 0.0);
    assert!((crate::fsr1_rcas_strength(1.0) - 0.8).abs() < 1e-6);
    assert!((crate::fsr1_rcas_strength(0.5) - 0.4).abs() < 1e-6);
    assert_eq!(
        crate::fsr1_rcas_strength(2.0),
        crate::fsr1_rcas_strength(1.0)
    );
    assert_eq!(crate::fsr1_rcas_strength(-1.0), 0.0);
}

/// FSR 1's three passes make GLSL (OpenGL 3.3, OpenGL ES 3.0) on both window formats: it is
/// kept to `textureLoad` and plain arithmetic for the old GL drivers it is meant for.
#[test]
fn fsr1_translates_to_glsl() {
    use wgpu::naga;
    use wgpu::naga::back::glsl;
    // (and the raw-input variant, OMSI_FSR_RAW_INPUT: not used on OpenGL, but it must make
    // the other backends' code, which the same translation checks)
    for (format, raw) in [
        (wgpu::TextureFormat::Bgra8UnormSrgb, false),
        (wgpu::TextureFormat::Rgba8Unorm, false),
        (wgpu::TextureFormat::Bgra8UnormSrgb, true),
    ] {
        let src = crate::shaders::fsr1_source_for(format, raw);
        assert_eq!(src.contains("const RAW_INPUT: bool = true;"), raw);
        let module = naga::front::wgsl::parse_str(&src)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&src)));
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("validate");
        let names: Vec<&str> = module
            .entry_points
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        for entry in ["vs_main", "fs_easu", "fs_easu_mid", "fs_rcas"] {
            assert!(names.contains(&entry), "{entry} in {names:?}");
        }
        for version in [
            glsl::Version::Desktop(330),
            glsl::Version::Embedded {
                version: 300,
                is_webgl: false,
            },
        ] {
            let options = glsl::Options {
                version,
                ..Default::default()
            };
            for entry in &module.entry_points {
                let (module, info) = naga::back::pipeline_constants::process_overrides(
                    &module,
                    &info,
                    Some((entry.stage, &entry.name)),
                    &Default::default(),
                )
                .expect("overrides");
                let pipeline = glsl::PipelineOptions {
                    shader_stage: entry.stage,
                    entry_point: entry.name.clone(),
                    multiview: None,
                };
                let mut out = String::new();
                glsl::Writer::new(
                    &mut out,
                    &module,
                    &info,
                    &options,
                    &pipeline,
                    Default::default(),
                )
                .and_then(|mut w| w.write())
                .unwrap_or_else(|e| panic!("{format:?} {version:?} {}: {e:?}", entry.name));
            }
        }
    }
}

/// FSR 1 draws the scene smaller, and the textures with a mip bias of log2 of the scale (AMD's
/// advice): a checkered wall facing the camera then keeps its checks - not the grey of the
/// smaller picture's mip - and shows no more of them than the picture drawn at the window's
/// own size (the bias stops at the window's size). (Not as much as it: the half-size picture
/// scaled up cannot hold checks of a pixel or so.)
/// The wall is square on to the camera and its texels as wide as they are high, a little
/// over one to the pixel at the window's size: with texels much longer one way than the
/// other, anisotropic filtering (Metal's) chose its mip from the short side, the top one with
/// the bias or without it, and the test saw no difference.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn fsr1_textures_keep_their_detail_with_the_mip_bias() {
    let (w, h) = (384, 256);
    let side = 64u32;
    let rgba: Vec<u8> = (0..side * side)
        .flat_map(|i| {
            if (i % side + i / side) % 2 == 0 {
                [20u8, 20, 20, 255]
            } else {
                [235, 235, 235, 255]
            }
        })
        .collect();
    let data = omsi_texture::TextureData {
        width: side,
        height: side,
        format: omsi_texture::PixelFormat::Rgba8,
        levels: vec![rgba],
        has_alpha: false,
        gpu_mips: true,
    };
    let wall = MeshData {
        positions: vec![
            Vec3::new(-10.0, 20.0, -2.0),
            Vec3::new(10.0, 20.0, -2.0),
            Vec3::new(10.0, 20.0, 12.0),
            Vec3::new(-10.0, 20.0, 12.0),
        ],
        normals: vec![-Vec3::Y; 4],
        // (20 x 14 m, 11 pixels to the metre at 20 m: 1.3 texels to the pixel at the window's
        // size, 2.6 in the half-size picture - its mips' grey without the bias)
        uvs: vec![
            glam::Vec2::new(0.0, 0.0),
            glam::Vec2::new(4.5, 0.0),
            glam::Vec2::new(4.5, 3.15),
            glam::Vec2::new(0.0, 3.15),
        ],
        ranges: vec![(0, 6, 0)],
        indices: vec![0, 1, 2, 0, 2, 3],
        one_sided: false,
    };
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        ..Default::default()
    };
    let shot = |scale: f32, fsr: bool, bias: bool| {
        let mut r = renderer(scale, fsr);
        let mut scene = r.new_scene();
        let tex = r.add_texture_data(&mut scene, &data);
        let mesh = r.add_mesh(&mut scene, &wall);
        let mat = r.add_material(&mut scene, Some(tex), AlphaMode::Opaque, [1.0; 4], true);
        r.add_instance(&mut scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![mat]);
        if fsr {
            assert!(r.set_upscaler(true, 0.0, scale));
        }
        r.scale.fsr_mip_bias_off.set(!bias);
        let square_on = Camera {
            pitch: 0.0,
            ..camera()
        };
        r.render_to_image(&mut scene, w, h, &square_on, &lighting)
            .unwrap()
    };
    // how much the picture changes from one pixel to the next across: the checks' contrast
    let detail = |img: &[u8]| -> f64 {
        (0..h as usize)
            .flat_map(|y| (1..w as usize).map(move |x| (x, y)))
            .map(|(x, y)| {
                (img[(y * w as usize + x) * 4 + 1] as f64
                    - img[(y * w as usize + x - 1) * 4 + 1] as f64)
                    .abs()
            })
            .sum()
    };
    let native = detail(&shot(1.0, false, false));
    let with = detail(&shot(0.5, true, true));
    let without = detail(&shot(0.5, true, false));
    eprintln!("detail: native {native}, FSR 50 % with the bias {with}, without {without}");
    assert!(
        with > without * 4.0,
        "the checks kept with the bias, grey without: native {native}, with {with}, without {without}"
    );
    assert!(
        with < native * 1.3,
        "not sharper than the full-size picture: native {native}, with {with}"
    );
}

/// Apple's MetalFX on a Mac: a still scene drawn at half the window's size settles, over the
/// frames of a jitter cycle, nearer the picture drawn at full size than the same half-sized
/// picture merely stretched. A jitter of the wrong sign leaves it blurred.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn metalfx_settles_on_the_full_sized_picture() {
    let (w, h) = (384, 256);
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        ..Default::default()
    };
    let mut full = renderer(1.0, false);
    let mut scene = rails_scene(&mut full);
    let reference = full
        .render_to_image(&mut scene, w, h, &camera(), &lighting)
        .unwrap();
    let mut half = renderer(0.5, false);
    let mut scene = rails_scene(&mut half);
    let stretched = half
        .render_to_image(&mut scene, w, h, &camera(), &lighting)
        .unwrap();

    let mut r = upscaled_renderer();
    assert_eq!(
        r.options.temporal.map(|t| t.upscaler),
        Some(TemporalUpscaler::MetalFx),
        "MetalFX is not offered on this Mac's Metal"
    );
    let mut scene = rails_scene(&mut r);
    let tex = r.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = tex.create_view(&Default::default());
    // (two jitter cycles of a picture scaled up twice: 32 frames each)
    for _ in 0..64 {
        r.render_window(&mut scene, &view, w, h, &camera(), &lighting);
    }
    assert!(
        r.temporal.is_some() && !r.temporal_failed,
        "MetalFX did not start, or gave up"
    );
    assert_eq!(r.temporal_render_size((w, h)), (w / 2, h / 2));
    let upscaled = r
        .temporal_picture(w, h)
        .expect("an upscaled picture")
        .unwrap();
    assert!(
        upscaled
            .chunks(4)
            .filter(|p| p[0] > 120 && p[1] < 60)
            .count()
            > 50,
        "the rails upscaled"
    );
    let (settled, plain) = (
        difference(&reference, &upscaled),
        difference(&reference, &stretched),
    );
    // (measured on an Apple M2: 0.29 against the stretched picture's 0.66; with the jitter
    // of the wrong sign on one axis 0.39 or 0.57, on both 0.62)
    assert!(
        settled < 0.55 * plain,
        "MetalFX's picture ({settled}) is not much nearer the full-sized one than the stretched picture ({plain})"
    );
}

/// MetalFX's frame interpolator (macOS 26 and newer) makes the picture between two frames of a
/// camera that moves: nearer to each of them than they are to each other. What lies over the
/// scene only in the finished picture (the HUD) stays where it is.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn metalfx_makes_the_frame_between_two() {
    let (w, h) = (384u32, 256u32);
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        ..Default::default()
    };
    let mut r = upscaled_renderer();
    let generation = match crate::temporal::FrameGeneration::load(&r.device) {
        Ok(g) => g,
        Err(e) => return eprintln!("skipped: {e:#}"),
    };
    r.set_frame_generation(Some(generation.clone()));
    let mut scene = rails_scene(&mut r);
    let srgb = wgpu::TextureFormat::Rgba8UnormSrgb;
    let (drawn, view) =
        crate::temporal::metalfx_frames::window_picture(&r.device, &r.queue, "drawn", srgb, (w, h));
    let (made, _) =
        crate::temporal::metalfx_frames::window_picture(&r.device, &r.queue, "made", srgb, (w, h));
    let mut cam = camera();
    for _ in 0..32 {
        r.render_window(&mut scene, &view, w, h, &cam, &lighting);
    }
    // a "HUD": a yellow block over the finished picture only
    let (hud_x, hud_y, hud_w, hud_h) = (24u32, 200u32, 48u32, 24u32);
    let yellow = [255u8, 220, 0, 255].repeat((hud_w * hud_h) as usize);
    let in_hud = |i: usize| {
        let (x, y) = (i as u32 % w, i as u32 / w);
        (hud_x + 4..hud_x + hud_w - 4).contains(&x) && (hud_y + 4..hud_y + hud_h - 4).contains(&y)
    };
    // (MetalFX's first two pictures after a gap are the frame's own: its history starts there)
    let mut pictures = Vec::new();
    for _ in 0..4 {
        cam.position.x += 0.5;
        r.render_window(&mut scene, &view, w, h, &cam, &lighting);
        r.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &drawn,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: hud_x,
                    y: hud_y,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &yellow,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * hud_w),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: hud_w,
                height: hud_h,
                depth_or_array_layers: 1,
            },
        );
        r.queue.submit(None);
        let inputs = generation
            .take()
            .expect("the upscaled frame handed to frame generation");
        assert!(
            inputs.last_picture.is_some() && !inputs.cut,
            "a frame to go from"
        );
        assert!(
            generation
                .generate(&r.queue, &inputs, &drawn, &made)
                .unwrap(),
            "a picture made"
        );
        // (read back behind MetalFX's work: the queue runs its buffers in order)
        pictures.push((
            r.read_texture(&drawn, wgpu::TextureAspect::All).unwrap(),
            r.read_texture(&made, wgpu::TextureAspect::All).unwrap(),
        ));
    }
    assert!(
        difference(&pictures[0].0, &pictures[0].1) < 0.01,
        "without history, the frame itself"
    );
    let (before, after, between) = (&pictures[2].0, &pictures[3].0, &pictures[3].1);
    let (apart, to_before, to_after) = (
        difference(before, after),
        difference(before, between),
        difference(between, after),
    );
    eprintln!(
        "the two frames {apart:.2} apart; the generated one {to_before:.2} from the first, {to_after:.2} from the second"
    );
    assert!(apart > 1.0, "the camera's move shows ({apart})");
    assert!(
        to_before < apart && to_after < apart && to_after > 0.5,
        "the generated frame ({to_before} and {to_after}) lies between the two ({apart})"
    );
    let hud: Vec<&[u8]> = between
        .chunks(4)
        .enumerate()
        .filter(|(i, _)| in_hud(*i))
        .map(|(_, p)| p)
        .collect();
    let off = hud
        .iter()
        .filter(|p| p[0] < 240 || p[1].abs_diff(220) > 12 || p[2] > 24)
        .count();
    eprintln!(
        "the HUD block in the generated frame: {off} of {} pixels off",
        hud.len()
    );
    assert!(
        off * 50 < hud.len(),
        "the HUD stays where it is in the generated frame ({off} of {} pixels off)",
        hud.len()
    );
    assert_eq!(r.frames_generated(), Some(4));
}

/// A picture that stands still has no motion (#4221): the w of a part's matrix columns carry
/// its draw order and depth plane (2.0 for most), and the motion prepass took the last frame's
/// matrix with them: nearly every part moved, and DLSS and FSR 3 shimmered on a still picture.
#[test]
#[ignore = "requires a graphics adapter and AMD's DLLs beside the test binary; run with --ignored on a GPU host"]
fn a_still_picture_has_no_motion() {
    let (w, h) = (192, 128);
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let temporal = Some(Temporal {
        upscaler: UPSCALER,
        quality: TemporalQuality::Native,
    });
    let options = RenderOptions {
        msaa: 1,
        ssao: false,
        shadow_size: 512,
        fxaa: false,
        render_scale: 1.0,
        temporal,
        ..Default::default()
    };
    let mut r = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        options,
    ))
    .expect("test renderer");
    let mut scene = rails_scene(&mut r);
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        ..Default::default()
    };
    let tex = r.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = tex.create_view(&Default::default());
    for _ in 0..3 {
        r.render_window(&mut scene, &view, w, h, &camera(), &lighting);
    }
    let Some(t) = r.temporal.as_ref().and_then(|d| d.targets.as_ref()) else {
        return;
    };
    let motion = r.read_texture(&t.motion, wgpu::TextureAspect::All).unwrap();
    let most = motion
        .chunks_exact(4)
        .map(|p| half(&p[0..]).hypot(half(&p[2..])))
        .fold(
            0.0f32,
            |a, m| if m.is_nan() { f32::INFINITY } else { a.max(m) },
        );
    assert!(most < 0.01, "a still picture moved by {most} pixels");
}

/// A half float (`Rg16Float`'s channels), little-endian.
fn half(b: &[u8]) -> f32 {
    let h = u16::from_le_bytes([b[0], b[1]]);
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let (exp, frac) = (((h >> 10) & 0x1f) as i32, (h & 0x3ff) as f32);
    sign * match exp {
        0 => frac * 2f32.powi(-24),
        31 => f32::INFINITY,
        e => (1.0 + frac / 1024.0) * 2f32.powi(e - 15),
    }
}

/// FSR 3 is FSR 3 on every card, FSR 4 is FSR 4 on a card that runs it, and both settle on the
/// full-sized picture.
#[cfg(windows)]
fn runs_as_asked_and_settles(backends: wgpu::Backends, upscaler: TemporalUpscaler) {
    let _ = env_logger::try_init();
    let (w, h) = (384, 256);
    let lighting = Lighting {
        shadows: false,
        fog_density: 0.0,
        ..Default::default()
    };
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let options = RenderOptions {
        ssao: false,
        shadow_size: 1024,
        fxaa: false,
        temporal: Some(Temporal {
            upscaler,
            quality: TemporalQuality::Performance,
        }),
        ..Default::default()
    };
    let mut r = pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        options,
    ))
    .expect("test renderer");
    let mut scene = rails_scene(&mut r);
    let tex = r.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = tex.create_view(&Default::default());
    for _ in 0..64 {
        r.render_window(&mut scene, &view, w, h, &camera(), &lighting);
    }
    let what = format!("{upscaler:?} on {backends:?}, {}", r.adapter_name);
    assert!(r.temporal.is_some() && !r.temporal_failed, "{what}: off");
    let adapter = r.device.adapter_info();
    let runs_fsr4 = omsi_cfg::upscaler_files::fsr4_candidate(adapter.vendor, &adapter.name);
    let expected = match upscaler {
        TemporalUpscaler::Fsr4 if runs_fsr4 => "FSR 4",
        _ => "FSR 3",
    };
    assert_eq!(r.fsr_label(), Some(expected), "{what}");
    let picture = r
        .temporal_picture(w, h)
        .expect("an upscaled picture")
        .unwrap();
    let plain = |scale| {
        let mut r = renderer(scale, false);
        let mut scene = rails_scene(&mut r);
        r.render_to_image(&mut scene, w, h, &camera(), &lighting)
            .unwrap()
    };
    let (reference, stretched) = (plain(1.0), plain(0.5));
    let settled = difference(&reference, &picture);
    let stretched = difference(&reference, &stretched);
    println!("{what}: {settled:.3}, stretched {stretched:.3}");
    assert!(
        settled < 0.75 * stretched,
        "{what}: {settled} against {stretched}"
    );
    // Change the internal resolution in both directions without rebuilding the renderer.
    assert!(r.can_adjust_fsr());
    for quality in [
        TemporalQuality::Quality,
        TemporalQuality::Balanced,
        TemporalQuality::Performance,
        TemporalQuality::Quality,
    ] {
        r.options.temporal.as_mut().unwrap().quality = quality;
        for _ in 0..4 {
            r.render_window(&mut scene, &view, w, h, &camera(), &lighting);
        }
        let size = crate::temporal::fallback_render_size(quality, (w, h));
        assert_eq!(
            r.last_fsr_frame(),
            Some((expected, size)),
            "{what} {quality:?}"
        );
        let pixels = r.temporal_picture(w, h).unwrap().unwrap();
        assert_eq!(pixels.len(), (w * h * 4) as usize);
        assert!(
            pixels.chunks_exact(4).any(|p| p[0] > p[1]),
            "missing rails at {quality:?}"
        );
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires a graphics adapter and AMD's DLLs beside the test binary; run with --ignored --test-threads=1 on a GPU host"]
fn fsr3_on_directx12_settles_on_the_full_sized_picture() {
    runs_as_asked_and_settles(wgpu::Backends::DX12, TemporalUpscaler::Fsr3);
}

#[cfg(windows)]
#[test]
#[ignore = "requires a graphics adapter and AMD's DLLs beside the test binary; run with --ignored --test-threads=1 on a GPU host"]
fn fsr4_on_directx12_settles_on_the_full_sized_picture() {
    runs_as_asked_and_settles(wgpu::Backends::DX12, TemporalUpscaler::Fsr4);
}

#[cfg(windows)]
#[test]
#[ignore = "requires a graphics adapter and AMD's DLLs beside the test binary; run with --ignored --test-threads=1 on a GPU host"]
fn fsr3_on_vulkan_settles_on_the_full_sized_picture() {
    runs_as_asked_and_settles(wgpu::Backends::VULKAN, TemporalUpscaler::Fsr3);
}

#[cfg(windows)]
#[test]
#[ignore = "requires a graphics adapter and AMD's DLLs beside the test binary; run with --ignored --test-threads=1 on a GPU host"]
fn fsr4_on_vulkan_settles_on_the_full_sized_picture() {
    runs_as_asked_and_settles(wgpu::Backends::VULKAN, TemporalUpscaler::Fsr4);
}
