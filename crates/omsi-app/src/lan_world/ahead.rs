//! The pictures of the host's vehicles, read on the workers and uploaded one a frame before the
//! first car of them is drawn.

use super::*;
use crate::scene::VehicleKey;

type Picture = (Arc<VehicleType>, Option<usize>);

/// Repaints are compressed from pictures of tens of megabytes.
const AT_ONCE: usize = 2;

#[derive(Default)]
pub(super) struct Ahead {
    reading: HashMap<VehicleKey, Picture>,
    read: Arc<parking_lot::Mutex<Vec<VehicleKey>>>,
}

impl Ahead {
    pub(super) fn upload_one(&mut self, world: &World, renderer: &Renderer, scene: &mut Scene) {
        let Some(key) = self.read.lock().pop() else {
            return;
        };
        if let Some((ty, scheme)) = self.reading.remove(&key) {
            world.precache_vehicle(renderer, scene, &ty, scheme);
        }
    }

    /// Whether `key` is to be read now: not read already, and no more than `AT_ONCE`.
    fn take_on(&mut self, key: &VehicleKey, ty: &Arc<VehicleType>, scheme: Option<usize>) -> bool {
        if self.reading.len() >= AT_ONCE || self.reading.contains_key(key) {
            return false;
        }
        self.reading.insert(key.clone(), (ty.clone(), scheme));
        true
    }

    /// Whether all of `pictures` are on the graphics card; those that are not are asked for.
    pub(super) fn ready(
        &mut self,
        pictures: Vec<Picture>,
        world: &World,
        renderer: &Renderer,
    ) -> bool {
        let mut ready = true;
        for (ty, scheme) in pictures {
            let key = (ty.made_of(), scheme);
            if world.has_vehicle_set(&key) {
                continue;
            }
            ready = false;
            if !self.take_on(&key, &ty, scheme) {
                continue;
            }
            let (prefetch, read) = (world.vehicle_prefetch(renderer), self.read.clone());
            crate::threads::background_pool().spawn(move || {
                prefetch.prefetch(&ty, scheme);
                read.lock().push(key);
            });
        }
        ready
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_pictures_are_read_at_once_and_none_twice() {
        let (root, size) = (std::env::temp_dir(), [4.5, 1.8, 1.5]);
        let ty = omsi_lan::mods::placeholder::green(&root, size).expect("a box");
        let key = |scheme| (ty.made_of(), scheme);
        let mut ahead = Ahead::default();
        assert!(ahead.take_on(&key(None), &ty, None));
        assert!(!ahead.take_on(&key(None), &ty, None));
        assert!(ahead.take_on(&key(Some(0)), &ty, Some(0)));
        assert!(!ahead.take_on(&key(Some(1)), &ty, Some(1)));
        ahead.reading.remove(&key(None));
        assert!(ahead.take_on(&key(Some(1)), &ty, Some(1)));
    }
}
