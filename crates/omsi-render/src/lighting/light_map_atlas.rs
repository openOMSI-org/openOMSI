//! The night light maps of the tiles around the camera, in one picture.

use crate::*;

/// The light map atlas: tiles a side and pixels a tile.
pub const LM_ATLAS_TILES: u32 = 5;
pub const LM_TILE_PX: u32 = 256;
pub(crate) type LightMapSlots =
    [Option<Option<Arc<omsi_texture::Image>>>; (LM_ATLAS_TILES * LM_ATLAS_TILES) as usize];

impl Renderer {
    /// Put a tile's light map into its place of the atlas (`slot`: column from the west, row
    /// from the north, 0..5); a picture of another size is scaled to 256 px. A slot that
    /// holds that picture already is left as it is: whether it was written.
    pub fn set_light_map_tile(
        &self,
        slot: (u32, u32),
        img: Option<&Arc<omsi_texture::Image>>,
    ) -> bool {
        {
            let mut slots = self.lights.lm_held.borrow_mut();
            let held = &mut slots[(slot.1 * LM_ATLAS_TILES + slot.0) as usize];
            let same = held.as_ref().is_some_and(|held| match (held, img) {
                (Some(held), Some(img)) => Arc::ptr_eq(held, img),
                (None, None) => true,
                _ => false,
            });
            if same {
                return false;
            }
            *held = Some(img.cloned());
        }
        self.light_maps_changed();
        let n = LM_TILE_PX as usize;
        let mut px = vec![0u8; n * n * 4];
        if let Some(img) = img.filter(|i| i.width > 0 && i.height > 0) {
            for y in 0..n {
                for x in 0..n {
                    let sx = x * img.width as usize / n;
                    let sy = y * img.height as usize / n;
                    let o = (sy * img.width as usize + sx) * 4;
                    px[(y * n + x) * 4..(y * n + x) * 4 + 4].copy_from_slice(&img.rgba[o..o + 4]);
                }
            }
        }
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.lights.lm_atlas,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: slot.0 * LM_TILE_PX,
                    y: slot.1 * LM_TILE_PX,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &px,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(LM_TILE_PX * 4),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: LM_TILE_PX,
                height: LM_TILE_PX,
                depth_or_array_layers: 1,
            },
        );
        true
    }

    /// Where the light map atlas lies: its south-west corner (world x, y) and its side (m).
    pub fn set_light_map_place(&self, x: f64, y: f64, side: f64) {
        if self.lights.lm_place.replace((x, y, side)) != (x, y, side) {
            self.light_maps_changed();
        }
    }

    fn light_maps_changed(&self) {
        let revision = &self.lights.lm_revision;
        revision.set(revision.get().wrapping_add(1));
    }

    pub(crate) fn vehicle_light(&self) -> VehicleLight<'_> {
        VehicleLight {
            slots: self.lights.lm_held.borrow(),
            place: self.lights.lm_place.get(),
            last: None,
        }
    }

    /// Have the vehicles written again whose light the newly placed maps change.
    pub(crate) fn relight_vehicles(&self, scene: &mut Scene) {
        let revision = self.lights.lm_revision.get();
        if scene.lit_revision == revision || scene.dirty {
            return;
        }
        scene.lit_revision = revision;
        let mut light = self.vehicle_light();
        for k in 0..scene.uploaded_instances.min(scene.instances.len()) {
            let i = &scene.instances[k];
            if i.vehicle_part()
                && scene
                    .cpu_params
                    .get(i.base as usize * 2)
                    .is_some_and(|p| p[1] != light.code(i))
            {
                Self::mark_changed(scene, k);
            }
        }
    }
}

/// A light map's colour (0..1, bilinear) at a place of its tile, in parts of the tile's side
/// from the west and from the south.
pub fn light_map_colour(img: &omsi_texture::Image, east: f64, north: f64) -> Option<Vec3> {
    let (w, h) = (img.width as usize, img.height as usize);
    if w == 0 || h == 0 || img.rgba.len() < w * h * 4 {
        return None;
    }
    let u = (east * w as f64 - 0.5).clamp(0.0, (w - 1) as f64);
    let v = ((1.0 - north) * h as f64 - 0.5).clamp(0.0, (h - 1) as f64);
    let (x0, y0) = (u.floor() as usize, v.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = ((u - x0 as f64) as f32, (v - y0 as f64) as f32);
    let px = |x: usize, y: usize| {
        let i = (y * w + x) * 4;
        Vec3::new(
            img.rgba[i] as f32,
            img.rgba[i + 1] as f32,
            img.rgba[i + 2] as f32,
        ) / 255.0
    };
    let top = px(x0, y0).lerp(px(x1, y0), fx);
    let bottom = px(x0, y1).lerp(px(x1, y1), fx);
    Some(top.lerp(bottom, fy))
}

/// The light the map throws on the vehicles at their place, as their entries carry it.
pub(crate) struct VehicleLight<'a> {
    slots: std::cell::Ref<'a, LightMapSlots>,
    place: (f64, f64, f64),
    last: Option<(DVec3, f32)>,
}

impl VehicleLight<'_> {
    /// An entry's second parameter: 0 hidden, 1 shown, from 2 on shown in the light map's
    /// colour (8 bits each for red, green and blue; `vehicle_map_light` in 09_vanilla.wgsl).
    pub(crate) fn code(&mut self, i: &Instance) -> f32 {
        if !i.visible {
            return 0.0;
        }
        if !i.vehicle_part() {
            return 1.0;
        }
        match self.last {
            Some((origin, code)) if origin == i.origin => code,
            _ => {
                let code = self.at(i.origin).map_or(1.0, |c| {
                    let [r, g, b] = (c * 255.0).round().to_array();
                    // (a 32 bit float counts exactly up to 2^24)
                    (2.0 + r + g * 256.0 + b * 65536.0).min(16_777_216.0)
                });
                self.last = Some((i.origin, code));
                code
            }
        }
    }

    fn at(&self, pos: DVec3) -> Option<Vec3> {
        let (x, y, side) = self.place;
        if side <= 0.0 {
            return None;
        }
        let n = LM_ATLAS_TILES as f64;
        let (east, north) = ((pos.x - x) / side * n, (pos.y - y) / side * n);
        if !(0.0..n).contains(&east) || !(0.0..n).contains(&north) {
            return None;
        }
        let slot = (LM_ATLAS_TILES as usize - 1 - north as usize) * LM_ATLAS_TILES as usize
            + east as usize;
        let img = self.slots[slot].as_ref()?.as_ref()?;
        light_map_colour(img, east.fract(), north.fract())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vehicle_takes_the_colour_of_the_tile_it_stands_on() {
        let map = |rgb: [u8; 3]| {
            Some(Some(Arc::new(omsi_texture::Image {
                width: 1,
                height: 1,
                rgba: vec![rgb[0], rgb[1], rgb[2], 255],
                has_alpha: false,
            })))
        };
        let mut slots = LightMapSlots::default();
        // (the slots go from the north-west)
        slots[0] = map([1, 2, 3]);
        slots[24] = map([200, 100, 50]);
        let slots = std::cell::RefCell::new(slots);
        let light = VehicleLight {
            slots: slots.borrow(),
            place: (-750.0, -750.0, 1500.0),
            last: None,
        };
        let at = |x: f64, y: f64| {
            light
                .at(DVec3::new(x, y, 0.0))
                .map(|c| (c * 255.0).round().to_array())
        };
        assert_eq!(at(-700.0, 700.0), Some([1.0, 2.0, 3.0]));
        assert_eq!(at(700.0, -700.0), Some([200.0, 100.0, 50.0]));
        assert_eq!(at(0.0, 0.0), None, "no light map there");
        assert_eq!(at(800.0, 0.0), None, "outside the atlas");
    }
}
