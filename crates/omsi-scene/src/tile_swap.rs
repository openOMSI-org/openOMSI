//! A loaded tile read again (another season, a chrono scenario): the old one stays until the
//! new one stands.
use super::*;

impl World {
    pub(super) fn drop_ground(&self, key: (i32, i32)) {
        self.litter.lock().remove(&key);
        let with_tile = self.data.snapshot();
        self.data.update(|d| {
            let g = Arc::make_mut(&mut d.ground);
            g.terrains.remove(&key);
            g.surfaces.remove(&key);
        });
        crate::threads::drop_later(with_tile);
    }

    /// Tile `key` is about to be read again: what is drawn of it, its lamps, stops and
    /// obstacles stay as they are until [`World::release_leaving`].
    pub(super) fn retire_tile(&self, key: (i32, i32), audio: Option<&omsi_audio::AudioEngine>) {
        let Some(state) = self.tile_state.lock().remove(&key) else {
            return;
        };
        self.particle_objects.lock().remove(&key);
        self.particle_sleepers.lock().retain(|(k, _)| *k != key);
        self.scripted.lock().drop_tile(key, audio);
        self.forget_records(key, &state);
        self.leaving.lock().insert(key, state);
    }

    /// The old self of tile `key` goes, if it has one: `Some(true)` when object types went
    /// with it.
    pub(super) fn release_leaving(
        &self,
        renderer: &Renderer,
        scene: &mut Scene,
        key: (i32, i32),
    ) -> Option<bool> {
        let state = self.leaving.lock().remove(&key)?;
        let freed = self.gpu.lock().release_tile(renderer, scene, state.gpu);
        if !self.tile_state.lock().contains_key(&key) {
            self.light_maps.lock().remove(&key);
            self.drop_ground(key);
        }
        Some(freed > 0)
    }

    /// Read every type again when it is next asked for: the GPU side is kept by type, and the
    /// loaded tiles' types keep the textures of the season they were made in.
    pub(super) fn forget_types(&self) {
        let gone = (
            std::mem::take(&mut *self.object_types.lock()),
            std::mem::take(&mut *self.spline_types.lock()),
        );
        crate::threads::drop_later(gone);
    }
}
