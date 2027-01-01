//! People whose pictures are not read yet: drawn once a worker has read them.

use super::*;
use std::time::{Duration, Instant};

const WAIT_FOR_ALL: Duration = Duration::from_secs(1);
const FRAME_SHARE: Duration = Duration::from_millis(2);

type Waiting = (u32, Arc<HumanType>, usize, DVec3);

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
            self.waits = true;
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
        let key = (Arc::as_ptr(ty) as usize, variant);
        let made = |mi| self.gpu_materials.contains_key(&(key.0, variant, mi));
        if self.warm.ready.contains(&key) || (0..ty.meshes.len()).all(made) {
            return true;
        }
        if self.warm.reading.contains_key(&key) {
            return false;
        }
        let Some(files) = self.warm.files.get(&key) else {
            self.warm.look_up(key, ty, root);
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
            self.warm.read(key, ty.clone(), missing);
            false
        }
    }

    /// Who of those `waiting` enters the scene now, and the time a frame has for it. The first
    /// people enter together, in one frame: one by one between the map's tiles and cars, they
    /// made every later frame slower.
    fn entering(
        &mut self,
        mut waiting: Vec<Waiting>,
        now: Instant,
        root: &std::path::Path,
    ) -> (Vec<Waiting>, Option<Duration>) {
        let everybody = waiting.len();
        waiting.retain(|(_, ty, variant, _)| self.pictures_read(ty, *variant, root));
        let (until, entered) = self.first.get_or_insert((now + WAIT_FOR_ALL, false));
        if waiting.len() < everybody && now < *until && !*entered {
            return (Vec::new(), None);
        }
        (
            waiting,
            std::mem::replace(entered, true).then_some(FRAME_SHARE),
        )
    }

    fn anybody_waits(&mut self) -> bool {
        self.waits = self.waits && self.people.values().any(|p| p.waits.is_some());
        self.waits
    }

    /// Those who waited for their pictures get their meshes.
    pub(super) fn late_figures(&mut self, world: &World, renderer: &Renderer, scene: &mut Scene) {
        if !self.anybody_waits() {
            return;
        }
        self.warm.take_done();
        let started = Instant::now();
        let waits = |p: &omsi_sim::view_events::PersonFrame| {
            let (ty, variant) = self.people.get(&p.id)?.waits.clone()?;
            Some((p.id, ty, variant, p.position))
        };
        let waiting: Vec<_> = self.frame.people.iter().filter_map(waits).collect();
        if waiting.is_empty() {
            return;
        }
        let (entering, share) = self.entering(waiting, started, &world.root);
        for (id, ty, variant, position) in entering {
            if let Some(st) = self.people.get_mut(&id) {
                st.put_away(&mut self.spare, renderer, scene);
            }
            let meshes = self.make_meshes(world, renderer, scene, &ty, variant, position);
            if let Some(st) = self.people.get_mut(&id) {
                st.waits = None;
                st.made_as = (Arc::as_ptr(&ty) as usize, variant);
                st.change_meshes(meshes);
            }
            if share.is_some_and(|s| started.elapsed() >= s) {
                break;
            }
        }
    }
}

#[cfg(test)]
#[path = "late_figures_tests.rs"]
mod late_figures_tests;
