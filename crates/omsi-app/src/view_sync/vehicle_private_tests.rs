//! The batched private-texture rule against the rule for one texture at a time.
use super::private_textures_that_can_wait;
use omsi_render::{AlphaMode, MaterialId, PbrMaps, Scene, TextureId};

/// The rule one texture at a time, as it was first written: the reference.
fn can_wait_alone(
    scene: &Scene,
    instances: &[usize],
    far: &[usize],
    own: &[MaterialId],
    tex: TextureId,
) -> bool {
    let uses_material = |&m: &usize| match scene.materials.get(m) {
        Some(mat) => mat.uses_texture(tex),
        None => true,
    };
    let uses = |i: usize| {
        let Some(inst) = scene.instances.get(i) else {
            return true;
        };
        inst.visible && inst.materials.iter().any(uses_material)
    };
    let used_by_pbr = scene
        .pbr_maps
        .iter()
        .any(|(&id, maps)| id == tex || maps.normal == Some(tex) || maps.orm == Some(tex));
    let overlay = scene.overlays.iter().any(|(id, _)| *id == tex);
    if instances.iter().copied().any(uses)
        || far.iter().copied().any(uses)
        || overlay
        || used_by_pbr
    {
        return false;
    }
    let mut owned = false;
    for (id, mat) in scene.materials.iter().enumerate() {
        if mat.uses_texture(tex) {
            if !own.contains(&id) {
                return false;
            }
            owned = true;
        }
    }
    owned && !(0..scene.instances.len()).any(uses)
}

/// xorshift: the same scenes on every run
struct Rng(u64);
impl Rng {
    fn next(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
    fn chance(&mut self, percent: usize) -> bool {
        self.next(100) < percent
    }
}

#[test]
fn one_pass_matches_the_rule_for_each_texture() {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = wgpu::Backends::NOOP;
    descriptor.backend_options.noop = wgpu::NoopBackendOptions { enable: true };
    let instance = wgpu::Instance::new(descriptor);
    let r = pollster::block_on(omsi_render::Renderer::new_with(
        &instance,
        None,
        Some(wgpu::TextureFormat::Rgba8UnormSrgb),
        Default::default(),
    ))
    .expect("renderer on the no-op device");
    let pixel = omsi_texture::Image {
        width: 1,
        height: 1,
        rgba: vec![255; 4],
        has_alpha: false,
    };
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let (mut deferred, mut eager) = (0, 0);
    for round in 0..60 {
        let mut scene = r.new_scene();
        let textures: Vec<TextureId> = (0..10)
            .map(|_| r.add_texture(&mut scene, &pixel, false))
            .collect();
        let mesh = r.add_mesh(
            &mut scene,
            &omsi_geometry::MeshData {
                positions: vec![glam::Vec3::ZERO; 3],
                normals: vec![glam::Vec3::Y; 3],
                uvs: vec![glam::Vec2::ZERO; 3],
                indices: vec![0, 1, 2],
                ranges: vec![(0, 3, 0)],
                one_sided: false,
            },
        );
        let pick = |rng: &mut Rng| textures[rng.next(textures.len())];
        let materials: Vec<MaterialId> = (0..14)
            .map(|_| {
                let diffuse = rng.chance(80).then(|| pick(&mut rng));
                let night = rng.chance(25).then(|| pick(&mut rng));
                r.add_material_night(
                    &mut scene,
                    diffuse,
                    AlphaMode::Opaque,
                    [1.0; 4],
                    false,
                    None,
                    night,
                )
            })
            .collect();
        let instances: Vec<usize> = (0..18)
            .map(|_| {
                let mut mats = vec![materials[rng.next(materials.len())]];
                if rng.chance(30) {
                    mats.push(materials[rng.next(materials.len())]);
                }
                // (now and then a material that is not there: everything fails open)
                if round % 15 == 7 && rng.chance(10) {
                    mats.push(10_000);
                }
                let i = r.add_instance(
                    &mut scene,
                    mesh,
                    glam::DVec3::ZERO,
                    glam::Mat4::IDENTITY,
                    mats,
                );
                scene.instances[i].visible = rng.chance(40);
                i
            })
            .collect();
        if rng.chance(30) {
            scene.pbr_maps.insert(
                pick(&mut rng),
                PbrMaps {
                    normal: rng.chance(50).then(|| pick(&mut rng)),
                    orm: None,
                    flags: [0.0; 4],
                },
            );
        }
        if rng.chance(20) {
            scene.overlays.push((pick(&mut rng), [0.0; 4]));
        }
        let own: Vec<MaterialId> = materials
            .iter()
            .copied()
            .filter(|_| rng.chance(70))
            .collect();
        let mut here: Vec<usize> = instances
            .iter()
            .copied()
            .filter(|_| rng.chance(30))
            .collect();
        let far: Vec<usize> = instances
            .iter()
            .copied()
            .filter(|_| rng.chance(10))
            .collect();
        // (an instance that is not there: fails open too)
        if round % 20 == 11 {
            here.push(99_999);
        }
        let candidates: Vec<TextureId> = (0..6).map(|_| pick(&mut rng)).collect();
        let mut batch = private_textures_that_can_wait(&scene, &here, &far, &own, &candidates);
        batch.sort_unstable();
        let mut alone: Vec<TextureId> = candidates
            .iter()
            .copied()
            .filter(|&t| can_wait_alone(&scene, &here, &far, &own, t))
            .collect();
        alone.sort_unstable();
        alone.dedup();
        assert_eq!(batch, alone, "round {round}");
        deferred += alone.len();
        eager += candidates.len() - alone.len();
    }
    // (the scenes exercised both answers)
    assert!(
        deferred > 20 && eager > 20,
        "{deferred} deferred, {eager} eager"
    );
}
