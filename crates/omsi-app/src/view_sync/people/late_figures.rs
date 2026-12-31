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
        let dirs = ty.texture_dirs(root);
        let mut missing: Vec<PathBuf> = Vec::new();
        for (mi, hm) in ty.meshes.iter().enumerate() {
            if self.gpu_materials.contains_key(&(tkey, variant, mi)) {
                continue;
            }
            for m in &hm.materials {
                if let Some(path) = avatars::material_texture(ty, &dirs, &m.texture, variant) {
                    if !self.gpu_textures.contains_key(&path)
                        && !self.warm.prepared.contains_key(&path)
                        && !missing.contains(&path)
                    {
                        missing.push(path);
                    }
                }
            }
        }
        missing.is_empty() || {
            self.warm.read((tkey, variant), ty.clone(), missing);
            false
        }
    }

    /// Those who waited for their pictures get their meshes, one set of pictures a frame.
    pub(super) fn late_figures(&mut self, world: &World, renderer: &Renderer, scene: &mut Scene) {
        let next = self.frame.people.iter().find_map(|p| {
            let st = self.people.get(&p.id)?;
            let (ty, variant) = st.waits.as_ref()?;
            let key = (Arc::as_ptr(ty) as usize, *variant);
            self.warm
                .is_read(key)
                .then(|| (p.id, ty.clone(), key.1, p.position))
        });
        let Some((id, ty, variant, position)) = next else {
            return;
        };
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

#[cfg(test)]
mod tests {
    use super::*;

    fn figure(dir: &std::path::Path) -> Arc<HumanType> {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("person.hum"), "[model]\nmodel.cfg\n").unwrap();
        std::fs::write(dir.join("model.cfg"), "").unwrap();
        std::fs::write(dir.join("coat.bmp"), "not a picture").unwrap();
        let mut ty = HumanType::load(&dir.join("person.hum")).unwrap();
        ty.meshes.push(omsi_sim::human::HumanMesh {
            data: Default::default(),
            materials: vec![omsi_o3d::Material {
                diffuse: [1.0; 4],
                specular: [0.0; 3],
                emissive: [0.0; 3],
                specular_power: 0.0,
                texture: "coat.bmp".into(),
                metallic_roughness: None,
            }],
            bones: Vec::new(),
            skin: Vec::new(),
            alpha: Vec::new(),
            morphs: Vec::new(),
        });
        Arc::new(ty)
    }

    #[test]
    fn nobody_vanishes_while_their_new_clothes_are_read() {
        let dir = std::env::temp_dir().join(format!("openomsi_late_{}", std::process::id()));
        let ty = figure(&dir);
        let key = (Arc::as_ptr(&ty) as usize, 1);
        let mut view = PeopleView::new();
        view.pictures_later = true;
        view.people.insert(
            7,
            PersonView {
                meshes: vec![(5, 3)],
                made_as: (key.0, 0),
                ..Default::default()
            },
        );

        assert!(view.changes_later(7, &ty, 1, &dir));
        assert_eq!(view.people[&7].meshes.len(), 1);
        assert!(view.hidden.is_empty());

        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !view.warm.is_read(key) {
            assert!(std::time::Instant::now() < until);
            std::thread::sleep(std::time::Duration::from_millis(2));
            view.warm.take_done();
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!view.changes_later(7, &ty, 1, &dir));

        view.retire_meshes(7);
        assert!(view.spare.contains_key(&(key.0, 0, 0)));
    }
}
