//! A person's meshes, textures and materials on the graphics card.

use super::*;

/// The meshes with their instances (hidden until posed), and the textures and materials made.
pub(crate) type Uploaded = (Vec<(MeshId, usize)>, (Vec<TextureId>, Vec<MaterialId>));

/// The bones and weights of `mesh`'s vertices as the GPU skins them.
pub fn skin_vertices(mesh: &omsi_sim::human::HumanMesh) -> Vec<omsi_render::SkinVertex> {
    let vertex = |i: &omsi_sim::human::Influence| omsi_render::SkinVertex {
        bones: i.slot,
        weights: i.weight,
    };
    mesh.skin.iter().map(vertex).collect()
}

pub(crate) fn upload(
    world: &crate::World,
    renderer: &Renderer,
    scene: &mut Scene,
    ty: &HumanType,
    at: DVec3,
) -> Uploaded {
    let mut meshes = Vec::new();
    let mut own = (Vec::new(), Vec::new());
    let dirs = ty.texture_dirs(&world.root);
    for hm in &ty.meshes {
        let mut mats = Vec::new();
        for (k, m) in hm.materials.iter().enumerate() {
            let look: Vec<&std::path::Path> = dirs.iter().map(|p| p.as_path()).collect();
            let tex = omsi_texture::find_texture(&m.texture, &look).and_then(|path| {
                if let Some(img) = character::picture(&path) {
                    return Some(renderer.add_texture_data(scene, &img));
                }
                let t = world
                    .textures
                    .get_gpu_fast(&path)
                    .map(|(img, _)| renderer.add_texture_data(scene, &img));
                world.textures.release(&path);
                t
            });
            own.0.extend(tex);
            let alpha = match hm.alpha.get(k).copied().unwrap_or(0) {
                1 => AlphaMode::Test,
                2 => AlphaMode::Blend,
                _ => AlphaMode::Opaque,
            };
            mats.push(renderer.add_material(scene, tex, alpha, [1.0; 4], false));
        }
        own.1.extend_from_slice(&mats);
        let id = renderer.add_mesh(scene, &hm.data);
        let inst = renderer.add_instance(scene, id, at, Mat4::IDENTITY, mats);
        // (hidden until `update` has posed and placed it: drawn as loaded, the figure
        // stood in the file's T-pose at the bus's origin, in the middle of the aisle)
        renderer.set_params(scene, inst, &[], false, &[]);
        meshes.push((id, inst));
    }
    (meshes, own)
}
