//! A driver's figure read from storage by a worker, before its bus needs it.

use super::*;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

impl DriverFigure {
    /// A worker reads what `new` takes from storage for `v`'s driver; true once it has. None
    /// where `v` has no driver's seat.
    pub fn read_ahead(
        world: &crate::World,
        v: &impl DriverCar,
        pick: u64,
    ) -> Option<Arc<AtomicBool>> {
        seat_of(v)?;
        let done = Arc::new(AtomicBool::new(false));
        let read_now = done.clone();
        read(
            world,
            move |map_dir, root| type_in(map_dir, root, pick),
            move |_| read_now.store(true, Ordering::Release),
        );
        Some(done)
    }
}

/// A worker reads the figure `find` names (from the map's folder and the content root) and its
/// pictures, then hands it to `then`.
pub(crate) fn read(
    world: &crate::World,
    find: impl FnOnce(&Path, &Path) -> Option<Arc<HumanType>> + Send + 'static,
    then: impl FnOnce(Option<Arc<HumanType>>) + Send + 'static,
) {
    let (map_dir, root) = (world.map_dir.clone(), world.root.clone());
    let textures = world.textures.clone();
    crate::threads::background_pool().spawn(move || {
        let found = find(&map_dir, &root);
        if let Some(ty) = &found {
            let dirs = ty.texture_dirs(&root);
            let look: Vec<&Path> = dirs.iter().map(|p| p.as_path()).collect();
            for m in ty.meshes.iter().flat_map(|hm| &hm.materials) {
                if let Some(path) = omsi_texture::find_texture(&m.texture, &look) {
                    textures.get_gpu_path(&path);
                }
            }
        }
        then(found);
    });
}
