//! Our own temporal anti-aliasing (`temporal/taa.rs`): it needs no vendor's DLLs, so these run
//! on any graphics card.

use super::*;

const SIZE: (u32, u32) = (384, 256);

fn renderer(temporal: Option<Temporal>, msaa: u32) -> Renderer {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    pollster::block_on(Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        RenderOptions {
            msaa,
            ssao: false,
            shadow_size: 512,
            fxaa: false,
            render_scale: 1.0,
            temporal,
            ..Default::default()
        },
    ))
    .expect("test renderer")
}

fn lighting() -> Lighting {
    Lighting {
        shadows: false,
        fog_density: 0.0,
        ..Default::default()
    }
}

fn camera(yaw: f32) -> Camera {
    Camera {
        position: DVec3::new(0.0, 0.0, 1.5),
        yaw,
        pitch: 0.0,
        roll: 0.0,
        fov_deg: 60.0,
        near: 0.1,
        far: 200.0,
    }
}

/// An upright quad `y` metres ahead, leaning by `lean` metres from its foot to its top.
fn quad(x: f32, half: f32, y: f32, lean: f32) -> MeshData {
    MeshData {
        positions: vec![
            Vec3::new(x - half, y, 0.0),
            Vec3::new(x + half, y, 0.0),
            Vec3::new(x + half + lean, y, 3.0),
            Vec3::new(x - half + lean, y, 3.0),
        ],
        normals: vec![-Vec3::Y; 4],
        uvs: vec![glam::Vec2::ZERO; 4],
        indices: vec![0, 1, 2, 0, 2, 3],
        ranges: vec![(0, 6, 0)],
        ..Default::default()
    }
}

/// Leaning white posts before a dark wall, one of them thinner than a pixel, and a red board
/// nearer to the camera: the instance returned.
fn posts(r: &mut Renderer) -> (Scene, usize) {
    let mut scene = r.new_scene();
    let mut add = |mesh: MeshData, color: [f32; 4]| {
        let mesh = r.add_mesh(&mut scene, &mesh);
        let mat = r.add_material(&mut scene, None, AlphaMode::Opaque, color, true);
        r.add_instance(&mut scene, mesh, DVec3::ZERO, Mat4::IDENTITY, vec![mat])
    };
    add(quad(0.0, 40.0, 12.0, 0.0), [0.05, 0.05, 0.05, 1.0]);
    for i in 0..7 {
        let half = if i == 3 { 0.008 } else { 0.06 };
        add(quad(-3.0 + i as f32, half, 6.0, 0.35), [1.0, 1.0, 1.0, 1.0]);
    }
    let board = add(quad(-1.2, 0.3, 4.0, 0.0), [1.0, 0.0, 0.0, 1.0]);
    (scene, board)
}

struct Window {
    r: Renderer,
    scene: Scene,
    board: usize,
    view: wgpu::TextureView,
    size: (u32, u32),
}

impl Window {
    fn new() -> Window {
        let mut r = renderer(Some(Temporal::TAA), 4);
        assert_eq!(
            (r.options.temporal, r.options.msaa),
            (Some(Temporal::TAA), 1)
        );
        let (scene, board) = posts(&mut r);
        let view = Self::target(&r, SIZE);
        Window {
            r,
            scene,
            board,
            view,
            size: SIZE,
        }
    }

    fn target(r: &Renderer, (width, height): (u32, u32)) -> wgpu::TextureView {
        r.device
            .create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default())
    }

    fn frame(&mut self, yaw: f32) -> Vec<u8> {
        self.seen_by(&camera(yaw))
    }

    fn seen_by(&mut self, camera: &Camera) -> Vec<u8> {
        let (w, h) = self.size;
        self.r
            .render_window(&mut self.scene, &self.view, w, h, camera, &lighting());
        assert!(
            self.r.temporal.is_some() && !self.r.temporal_failed,
            "TAA did not start, or gave up"
        );
        self.r.temporal_picture(w, h).expect("a picture").unwrap()
    }

    fn settle(&mut self, yaw: f32) -> Vec<u8> {
        (0..63).for_each(|_| drop(self.frame(yaw)));
        self.frame(yaw)
    }
}

/// The same scene without TAA: supersampled eight times a side, the picture anti-aliasing aims
/// at, and as it is, the one it starts from.
fn plain(yaw: f32) -> [Vec<u8>; 2] {
    let mut r = renderer(None, 1);
    let (mut scene, _) = posts(&mut r);
    [8, 1].map(|times| averaged(&mut r, &mut scene, times, yaw))
}

fn averaged(r: &mut Renderer, scene: &mut Scene, times: u32, yaw: f32) -> Vec<u8> {
    let (w, h) = SIZE;
    let big = r
        .render_to_image(scene, w * times, h * times, &camera(yaw), &lighting())
        .unwrap();
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            for c in 0..4 {
                let mut sum = 0u32;
                for dy in 0..times {
                    for dx in 0..times {
                        let at = ((y * times + dy) * w * times + x * times + dx) * 4 + c;
                        sum += big[at as usize] as u32;
                    }
                }
                out.push((sum / (times * times)) as u8);
            }
        }
    }
    out
}

/// With OMSI_TAA_TEST_PICTURES=<folder> the pictures compared are written there.
fn keep(name: &str, picture: &[u8]) {
    if let Some(dir) = std::env::var_os("OMSI_TAA_TEST_PICTURES") {
        let at = std::path::Path::new(&dir).join(format!("{name}.png"));
        image::save_buffer(at, picture, SIZE.0, SIZE.1, image::ColorType::Rgba8).unwrap();
    }
}

fn difference(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let sum: f64 = a.iter().zip(b).map(|(x, y)| x.abs_diff(*y) as f64).sum();
    sum / a.len() as f64
}

/// How many pixels are plainly red, and whether one lies left of `x`.
fn red(picture: &[u8], left_of: usize) -> (usize, usize) {
    let is = |p: &[u8]| p[0] as i32 - p[1] as i32 > 40;
    let all = picture.chunks_exact(4).filter(|p| is(p)).count();
    let left = picture
        .chunks_exact(4)
        .enumerate()
        .filter(|(i, p)| i % (SIZE.0 as usize) < left_of && is(p))
        .count();
    (all, left)
}

/// How much the post thinner than a pixel brightens the wall behind it.
fn wire(picture: &[u8]) -> f64 {
    let mean = |x: std::ops::Range<usize>| {
        let mut sum = 0.0;
        for y in 125..150 {
            for x in x.clone() {
                sum += picture[(y * SIZE.0 as usize + x) * 4 + 1] as f64;
            }
        }
        sum / (25 * x.len()) as f64
    };
    mean(190..210) - mean(212..222)
}

#[test]
fn the_shader_is_valid() {
    let module =
        naga::front::wgsl::parse_str(include_str!("../temporal/taa.wgsl")).expect("it must parse");
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .expect("it must be valid");
}

/// A view that stands still settles near the supersampled picture, and stays there: neither a
/// jitter of the wrong sign (a blurred picture) nor a flickering thin post passes.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn taa_settles_on_the_supersampled_picture() {
    let [aim, start] = plain(0.0);
    let mut w = Window::new();
    let settled = w.settle(0.0);
    let (taa, none) = (difference(&aim, &settled), difference(&aim, &start));
    let mut flicker = 0.0f64;
    let mut last = settled;
    for _ in 0..16 {
        let next = w.frame(0.0);
        flicker = flicker.max(difference(&last, &next));
        last = next;
    }
    keep("still_aim", &aim);
    keep("still_without", &start);
    keep("still_taa", &last);
    println!("TAA {taa:.3}, without {none:.3}, from frame to frame {flicker:.3}");
    let (wire, wanted) = (wire(&last), wire(&aim));
    println!("the wire {wire:.2} of {wanted:.2}");
    assert!(taa < 0.6 * none, "TAA {taa}, without {none}");
    assert!(
        wire > 0.6 * wanted,
        "a wire thinner than a pixel fades away: {wire} of {wanted}"
    );
    assert!(
        flicker < 0.15 * none,
        "the still picture flickers: {flicker}"
    );
}

/// While the view turns, the edges are still smoother than without TAA: the motion's sign and
/// its unit are the shader's.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn taa_smooths_a_turning_view() {
    let mut w = Window::new();
    let step = 0.23;
    let turned = (0..40).map(|i| w.frame(i as f32 * step)).last().unwrap();
    let yaw = 39.0 * step;
    let [aim, start] = plain(yaw);
    let (taa, none) = (difference(&aim, &turned), difference(&aim, &start));
    keep("turning_aim", &aim);
    keep("turning_without", &start);
    keep("turning_taa", &turned);
    println!("turning: TAA {taa:.3}, without {none:.3}");
    assert!(taa < 0.9 * none, "TAA {taa}, without {none}");
}

/// The share of the rows in which the post thinner than a pixel is plainly there: one broken
/// into dashes misses some.
fn unbroken(picture: &[u8], aim: &[u8]) -> f64 {
    let row = |p: &[u8], y: usize| {
        let at = |x: usize| p[(y * SIZE.0 as usize + x) * 4 + 1] as f64;
        let wall = (212..222).map(at).sum::<f64>() / 10.0;
        (190..210).map(|x| at(x) - wall).sum::<f64>()
    };
    let there = (120..155).filter(|&y| row(picture, y) > 0.4 * row(aim, y));
    there.count() as f64 / 35.0
}

/// A wire stays whole while the view turns, slowly or fast: the box remembers it on its way.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn taa_keeps_a_wire_whole_in_a_turning_view() {
    let [aim, start] = plain(0.0);
    let without = unbroken(&start, &aim);
    let mut w = Window::new();
    for step in [0.07f32, 0.23, 0.61, 1.7] {
        let (mut whole, mut strength, mut off) = (0.0, 0.0, 0.0);
        // (each run ends on the view of the aim, on another of the jitter's eight steps)
        for phase in 0..8 {
            let frames = 24 + phase;
            let last = (0..=frames).rev().map(|i| w.frame(i as f32 * step)).last();
            let last = last.unwrap();
            whole += unbroken(&last, &aim) / 8.0;
            strength += wire(&last) / wire(&aim) / 8.0;
            off += difference(&aim, &last) / 8.0;
            keep(&format!("wire_{step}"), &last);
        }
        println!(
            "{step} degrees a frame: whole {whole:.2} (without {without:.2}), strength {strength:.2}, off {off:.3}"
        );
        assert!(whole > 0.85, "the wire breaks up at {step}: {whole}");
        assert!(strength > 0.75, "the wire fades at {step}: {strength}");
    }
}

/// A board that crosses the picture leaves no trail behind it.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn taa_leaves_no_ghost_behind_what_moves() {
    let mut w = Window::new();
    let (still, _) = red(&w.settle(0.0), 0);
    assert!(still > 500, "the board is seen: {still}");
    let mut picture = Vec::new();
    for i in 1..=20 {
        let to = Mat4::from_translation(Vec3::new(i as f32 * 0.1, 0.0, 0.0));
        w.r.set_transform(&mut w.scene, w.board, DVec3::ZERO, to);
        picture = w.frame(0.0);
    }
    // (its left edge now: x = -1.2 - 0.3 + 2.0 at 4 m, 60 degrees over the picture's height)
    let focal = SIZE.1 as f32 / 2.0 / 30f32.to_radians().tan();
    let edge = SIZE.0 as f32 / 2.0 + 0.5 / 4.0 * focal;
    let (all, trail) = red(&picture, edge as usize - 3);
    println!("red: {still} still, {all} moving, {trail} behind it");
    assert!(all > still * 8 / 10, "the board is there: {all} of {still}");
    assert_eq!(trail, 0, "it left a trail");
}

/// Driving past a board leaves no trail of it on what comes out from behind it either: both
/// move as the view does, so the box remembers the board's edge there for a while.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn taa_leaves_no_ghost_behind_what_is_driven_past() {
    let mut w = Window::new();
    w.settle(0.0);
    for step in [0.01, 0.03, 0.08] {
        let mut aside = camera(0.0);
        let mut picture = Vec::new();
        for i in 0..24 {
            aside.position.x = -0.6 + i as f64 * step;
            picture = w.seen_by(&aside);
        }
        keep(&format!("past_{step}"), &picture);
        // (the board's right edge: x = -0.9 at 4 m)
        let focal = SIZE.1 as f64 / 2.0 / 30f64.to_radians().tan();
        let edge = SIZE.0 as f64 / 2.0 + (-0.9 - aside.position.x) / 4.0 * focal;
        let trail: Vec<i32> = (2..12)
            .map(|out| {
                let x = edge as usize + out;
                (110..150)
                    .map(|y| &picture[(y * SIZE.0 as usize + x) * 4..][..3])
                    .map(|p| p[0] as i32 - p[1] as i32)
                    .sum::<i32>()
                    / 40
            })
            .collect();
        println!("{step} m a frame: red 2 to 11 pixels past the board {trail:?}");
        assert!(trail.iter().all(|r| *r < 4), "a trail at {step}: {trail:?}");
    }
}

/// A cut to another view and a resized window start afresh: nothing of the last picture is in
/// the first one after it.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn taa_starts_afresh_after_a_cut_and_a_resize() {
    let mut w = Window::new();
    w.settle(0.0);
    let (seen, _) = red(&w.frame(180.0), 0);
    assert_eq!(seen, 0, "the board is still there after the cut");
    w.settle(0.0);
    w.size = (300, 200);
    w.view = Window::target(&w.r, w.size);
    let small = w.frame(0.0);
    assert_eq!(small.len(), 300 * 200 * 4);
    assert!(
        small
            .chunks_exact(4)
            .any(|p| p[0] as i32 - p[1] as i32 > 40)
    );
}

/// A rebuild (another shadow size) goes on with TAA; one without it frees it and brings the
/// player's multisampling back.
#[test]
#[ignore = "requires a graphics adapter; run with --ignored on a GPU host"]
fn taa_outlives_a_rebuild_and_can_be_turned_off() {
    let mut w = Window::new();
    w.frame(0.0);
    let shadows = RenderOptions {
        shadow_size: 1024,
        ..w.r.options
    };
    assert!(w.r.rebuild_with(&mut w.scene, shadows));
    assert_eq!(w.r.upscaler_in_use(SIZE.0, SIZE.1), Some("TAA"));
    w.frame(0.0);
    let off = RenderOptions {
        temporal: None,
        msaa: w.r.options.msaa_fallback,
        ..w.r.options
    };
    assert!(w.r.rebuild_with(&mut w.scene, off));
    assert!(w.r.temporal.is_none() && w.r.temporal_kept.is_none());
    assert_eq!(w.r.options.msaa, 4);
    // (and back on, as the optimiser takes back a step that did not help)
    let on = RenderOptions {
        temporal: Some(Temporal::TAA),
        ..w.r.options
    };
    assert!(w.r.rebuild_with(&mut w.scene, on));
    w.frame(0.0);
    assert_eq!(w.r.upscaler_in_use(SIZE.0, SIZE.1), Some("TAA"));
}
