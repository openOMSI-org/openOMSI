//! The pictures that change while the game runs: text textures, script textures and
//! `[htmltexture]` pages, put into their texture slots with their smaller levels.

use super::textures::fit_rgba;
use crate::pipelines::mip::MipAverage;
use crate::*;

impl Renderer {
    /// Replace the top pixels of a dynamic texture and rebuild its mip chain. Returns true
    /// when the texture had to be recreated (and its materials therefore need rebinding).
    /// This is used for OMSI script textures after `STFilter` and for text textures; their
    /// levels average colour and alpha each on its own, as OMSI's do (`MipAverage::Independent`).
    pub fn update_texture_mips(
        &self,
        scene: &mut Scene,
        id: TextureId,
        img: &omsi_texture::Image,
    ) -> bool {
        self.update_display(scene, id, (img.width, img.height), &img.rgba, true)
    }

    /// Update a dynamic picture and immediately rebind its materials if its allocation changed.
    /// For multiple updates, use `update_texture_mips` and batch the rebinds instead.
    pub fn update_texture_mips_rebound(
        &self,
        scene: &mut Scene,
        id: TextureId,
        img: &omsi_texture::Image,
    ) {
        if self.update_texture_mips(scene, id, img) {
            self.rebind_textures(scene, &[id]);
        }
    }

    /// [`Self::update_texture_mips`] for an `[htmltexture]` page (`MipAverage::Screen`).
    pub fn update_page_texture(
        &self,
        scene: &mut Scene,
        id: TextureId,
        img: &omsi_texture::Image,
    ) -> bool {
        let size = (img.width, img.height);
        self.update_display_averaged(scene, id, size, &img.rgba, Some(MipAverage::Screen))
    }

    /// Borrow a display from a traffic snapshot directly until the queue has
    /// copied its pixels. Returns true if its materials need rebinding.
    pub fn update_display(
        &self,
        scene: &mut Scene,
        id: TextureId,
        (width, height): (u32, u32),
        rgba: &[u8],
        mipmaps: bool,
    ) -> bool {
        let average = mipmaps.then_some(MipAverage::Independent);
        self.update_display_averaged(scene, id, (width, height), rgba, average)
    }

    /// `average` is how the smaller levels are made, `None` for a texture without them.
    fn update_display_averaged(
        &self,
        scene: &mut Scene,
        id: TextureId,
        (width, height): (u32, u32),
        rgba: &[u8],
        average: Option<MipAverage>,
    ) -> bool {
        let mipmaps = average.is_some();
        let need = (width as usize)
            .saturating_mul(height as usize)
            .saturating_mul(4);
        if id >= scene.textures.len() || need == 0 || rgba.len() < need {
            return false;
        }
        self.invalidate_texture_visibility(scene, id);
        let old = &scene.textures[id];
        let max = self.device.limits().max_texture_dimension_2d;
        let fitted = fit_rgba(width, height, rgba, true, max);
        let (width, height, rgba) = fitted
            .as_ref()
            .map(|img| (img.width, img.height, img.rgba.as_slice()))
            .unwrap_or((width, height, rgba));
        let levels = average.map_or(1, |mode| mode.levels(width, height));
        if mipmaps && (old.size != (width, height) || old.texture.mip_level_count() != levels) {
            let average = average.unwrap_or(MipAverage::Independent);
            let replacement = self.upload_rgba_mips_with(width, height, rgba, average);
            // (a failed allocation does not put a stand-in over a working display)
            if replacement.bytes == 0 {
                return false;
            }
            scene.textures[id] = replacement;
            return true;
        }
        self.write_pixels(old, width, height, rgba);
        if let (Some(average), true) = (average, levels > 1) {
            self.generate_mip_chain(&old.texture, levels, average);
        }
        false
    }
}
