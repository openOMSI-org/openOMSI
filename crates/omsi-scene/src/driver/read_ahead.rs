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
        Some(read(world, move |map_dir, root| {
            type_in(map_dir, root, pick)
        }))
    }
}

/// A worker reads the figure `find` names (from the map's folder and the content root) and its
/// pictures; true once it has.
pub(crate) fn read(
    world: &crate::World,
    find: impl FnOnce(&Path, &Path) -> Option<Arc<HumanType>> + Send + 'static,
) -> Arc<AtomicBool> {
    let done = Arc::new(AtomicBool::new(false));
    let (map_dir, root) = (world.map_dir.clone(), world.root.clone());
    let (textures, read) = (world.textures.clone(), done.clone());
    crate::threads::background_pool().spawn(move || {
        if let Some(ty) = find(&map_dir, &root) {
            let dirs = ty.texture_dirs(&root);
            let look: Vec<&Path> = dirs.iter().map(|p| p.as_path()).collect();
            for m in ty.meshes.iter().flat_map(|hm| &hm.materials) {
                if let Some(path) = omsi_texture::find_texture(&m.texture, &look) {
                    textures.get_gpu_path(&path);
                }
            }
        }
        read.store(true, Ordering::Release);
    });
    done
}
