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
            if self.reading.len() >= AT_ONCE || self.reading.contains_key(&key) {
                continue;
            }
            self.reading.insert(key.clone(), (ty.clone(), scheme));
            let (prefetch, read) = (world.vehicle_prefetch(renderer), self.read.clone());
            crate::threads::background_pool().spawn(move || {
                prefetch.prefetch(&ty, scheme);
                read.lock().push(key);
            });
        }
        ready
    }
}
