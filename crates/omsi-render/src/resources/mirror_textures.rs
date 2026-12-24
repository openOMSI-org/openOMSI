//! Mirror render textures: resizing one in place when its glass's tier changes, and
//! drawing a frame's mirrors as one batch behind a single union broadphase cull.

use crate::resources::{next_gen, texture_bytes, try_create_texture};
use crate::*;

impl Renderer {
    /// Resize a render texture in place: same `TextureId` (materials hold the id, not
    /// the texture), new wgpu texture underneath. Used by the mirrors, whose size
    /// follows how large their glass is on screen (see `render_mirrors` in the app):
    /// the setting is a ceiling and the tier drops to what the glass can show. The
    /// cached bundles that sampled the old texture are dropped, or they would keep
    /// showing it; frames already submitted keep the old texture alive on the GPU.
    /// False when the new texture could not be made (the old one stays).
    pub fn resize_render_texture(&mut self, scene: &mut Scene, id: TextureId, n: u32) -> bool {
        let Some(slot) = scene.textures.get_mut(id) else {
            return false;
        };
        if slot.size == (n, n) {
            return true;
        }
        let Some(texture) = try_create_texture(
            &self.device,
            &wgpu::TextureDescriptor {
                label: Some("render target"),
                size: wgpu::Extent3d {
                    width: n,
                    height: n,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
        ) else {
            return false;
        };
        let view = texture.create_view(&Default::default());
        slot.texture = texture;
        slot.view = view;
        slot.size = (n, n);
        slot.bytes = texture_bytes(self.format, n, n, 1);
        slot.generation = next_gen();
        self.history
            .mirror_bundles
            .borrow_mut()
            .retain(|m| m.0 != id);
        // the materials sampling this texture still bind the old view: without a
        // rebind they would keep showing the frozen old texture forever (the new
        // bind groups also break the kept main bundles' resource check, so the
        // window's picture re-records against the new texture)
        self.rebind_textures(scene, &[id]);
        true
    }

    /// Several pictures at once (a bus's mirrors): one union broadphase cull for the
    /// batch (`mirror_candidates`), then each picture's own cull over the candidates.
    pub fn render_to_textures(
        &mut self,
        scene: &mut Scene,
        items: &[(TextureId, Camera)],
        lighting: &Lighting,
        aspect: f32,
    ) {
        if items.len() > 1 {
            // The union test runs before the first view's normal prepare.
            // Include this frame's moving vehicles and any new instances.
            Self::prepare_bounds(scene);
            let cams: Vec<Camera> = items.iter().map(|(_, c)| *c).collect();
            self.cull_restrict = Some(self.mirror_candidates(scene, &cams, aspect));
        }
        self.mirror_coronas_ready = None;
        for (id, camera) in items {
            self.render_to_texture(scene, *id, camera, lighting, aspect);
        }
        self.cull_restrict = None;
        self.mirror_coronas_ready = None;
    }

    /// The current size of a render texture slot (the mirrors' dynamic sizing reads
    /// it to learn the tier it is actually drawn at).
    pub fn render_texture_size(&self, scene: &Scene, id: TextureId) -> Option<(u32, u32)> {
        scene.textures.get(id).map(|t| t.size)
    }
}
