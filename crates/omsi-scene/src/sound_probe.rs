//! What the world tells a vehicle's scripts of the ground: the surface under a tyre.

use super::*;

/// The houses around the listener.
pub fn houses(
    ground: &omsi_sim::world_data::GroundTiles,
    ear: DVec3,
) -> omsi_geometry::HousesAround<'_> {
    let size = tile_size();
    let [x, y] = [ear.x, ear.y].map(|v| (v / size).floor() as i32);
    let tiles = (-1..=1).flat_map(|j| (-1..=1).map(move |i| (x + i, y + j)));
    omsi_geometry::HousesAround::new(tiles.filter_map(|k| {
        let t = ground.surfaces.get(&k)?;
        Some((
            glam::DVec2::new(k.0 as f64, k.1 as f64) * size,
            &t.sound.houses,
        ))
    }))
}

impl World {
    /// OMSI's surface byte under a tyre whose contact is at `at` (see
    /// `TileSurface::surface_under`): the `[surface]` id in the low five bits, the texture's
    /// water flags above (`surface_byte`); `None` where no tile is loaded.
    pub fn surface_under(&self, at: DVec3) -> Option<u8> {
        let key = tile_key(at.x, at.y);
        let (lx, ly) = (
            (at.x - key.0 as f64 * tile_size()) as f32,
            (at.y - key.1 as f64 * tile_size()) as f32,
        );
        let data = self.data.peek();
        let terrain = data.ground.terrain_height(at.x, at.y).map(|h| h as f32);
        let s = data.ground.surfaces.get(&key)?;
        Some(s.surface_under(lx, ly, at.z as f32, terrain))
    }
}

impl World {
    /// What stands around `ear` for the ambience: the loaded tiles within earshot of a church
    /// bell, read from their sound data (see [`omsi_soundscape::place`]).
    pub fn sound_place(&self, ear: DVec3) -> omsi_soundscape::place::Place {
        let mut g = omsi_soundscape::place::Gather::new(ear);
        let reach = (omsi_soundscape::place::SPOT_REACH / tile_size()).ceil() as i32;
        let key = tile_key(ear.x, ear.y);
        let data = self.data.peek();
        let surfaces = &data.ground.surfaces;
        for dy in -reach..=reach {
            for dx in -reach..=reach {
                let k = (key.0 + dx, key.1 + dy);
                if let Some(s) = surfaces.get(&k) {
                    g.tile(
                        &s.sound,
                        DVec3::new(k.0 as f64 * tile_size(), k.1 as f64 * tile_size(), 0.0),
                    );
                }
            }
        }
        g.finish()
    }
}
