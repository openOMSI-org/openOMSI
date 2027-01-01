//! People whose pictures are not read yet: drawn once a worker has read them.

use super::*;

impl PeopleView {
    /// Whether person `id` keeps their body for now, as the pictures of the new clothes are
    /// not read yet (`late_figures` changes them).
    pub(super) fn changes_later(
        &mut self,
        id: u32,
        ty: &Arc<HumanType>,
        variant: usize,
        root: &std::path::Path,
    ) -> bool {
        let drawn = |st: &PersonView| st.avatar.is_none() && !st.meshes.is_empty();
        if !self.pictures_later
            || !self.people.get(&id).is_some_and(drawn)
            || self.pictures_read(ty, variant, root)
        {
            return false;
        }
        if let Some(st) = self.people.get_mut(&id) {
            st.waits = Some((ty.clone(), variant));
        }
        true
    }

    /// Whether `ty` can be drawn in these clothes without reading a picture; has the missing
    /// ones read on a worker if not.
    pub(super) fn pictures_read(
        &mut self,
        ty: &Arc<HumanType>,
        variant: usize,
        root: &std::path::Path,
    ) -> bool {
        let tkey = Arc::as_ptr(ty) as usize;
        if self.warm.is_read((tkey, variant)) {
            return true;
        }
        let made = |mi| self.gpu_materials.contains_key(&(tkey, variant, mi));
        if (0..ty.meshes.len()).all(made) {
            return true;
        }
        if self.warm.is_reading((tkey, variant)) {
            return false;
        }
        let Some(files) = self.warm.files.get(&(tkey, variant)) else {
            self.warm.look_up((tkey, variant), ty, root);
            return false;
        };
        let mut missing: Vec<PathBuf> = Vec::new();
        for path in files.iter().flatten().flatten() {
            if !self.gpu_textures.contains_key(path)
                && !self.warm.prepared.contains_key(path)
                && !missing.contains(path)
            {
                missing.push(path.clone());
            }
        }
        missing.is_empty() || {
            self.warm.read((tkey, variant), ty.clone(), missing);
            false
        }
    }

    /// Those who waited for their pictures get their meshes, all in one frame: entering one by
    /// one between the map's tiles and cars, they made every later frame slower.
    pub(super) fn late_figures(&mut self, world: &World, renderer: &Renderer, scene: &mut Scene) {
        let waits = |p: &omsi_sim::view_events::PersonFrame| {
            let (ty, variant) = self.people.get(&p.id)?.waits.clone()?;
            Some((p.id, ty, variant, p.position))
        };
        let waiting: Vec<_> = self.frame.people.iter().filter_map(waits).collect();
        let mut all_read = true;
        for (_, ty, variant, _) in &waiting {
            all_read &= self.pictures_read(ty, *variant, &world.root);
        }
        if !all_read {
            return;
        }
        for (id, ty, variant, position) in waiting {
            if let Some(st) = self.people.get_mut(&id) {
                st.put_away(&mut self.spare, renderer, scene);
            }
            let meshes = self.make_meshes(world, renderer, scene, &ty, variant, position);
            if let Some(st) = self.people.get_mut(&id) {
                st.waits = None;
                st.made_as = (Arc::as_ptr(&ty) as usize, variant);
                st.change_meshes(meshes);
            }
        }
    }
}

#[cfg(test)]
#[path = "late_figures_tests.rs"]
mod late_figures_tests;
