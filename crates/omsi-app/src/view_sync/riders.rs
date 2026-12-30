//! The people on openOMSI's bicycles, as the drivers of the timetable buses are kept: one read
//! at a time, made when a bicycle comes near, handed to the next one when it has gone.

use crate::driver::SnapshotBus;
use crate::scene::World;
use hashbrown::{HashMap, HashSet};
use omsi_render::{Renderer, Scene};
use omsi_scene::rider::{self, Helmets, Reading, Rider};
use omsi_sim::view_events::FrameSnapshot;

/// How many different people are kept before one gets on another bicycle.
const FIGURES: usize = 8;

#[derive(Default)]
pub(crate) struct Riders {
    on: HashMap<u64, Rider>,
    waiting: Vec<Rider>,
    reading: Option<Reading>,
    helmets: Option<Helmets>,
    gpu_skin: Option<bool>,
}

impl Riders {
    pub(crate) fn sync(
        &mut self,
        snap: &FrameSnapshot,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
    ) {
        let Some(eye) = snap.drivers_eye() else {
            return;
        };
        let dt = snap.drivers_dt().max(1.0 / 120.0);
        let mut there = HashSet::new();
        for bus in snap.driver_buses().iter().filter(|b| b.cyclist) {
            there.insert(bus.id);
            let car = SnapshotBus { snap, bus };
            if !self.on.contains_key(&bus.id) {
                let Some(rider) = self.next_rider(world, renderer, scene, &car) else {
                    continue;
                };
                self.on.insert(bus.id, rider);
            }
            if let Some(r) = self.on.get_mut(&bus.id) {
                let away = (bus.position - eye).length() as f32;
                r.update(renderer, scene, &car, bus.speed, dt, away);
            }
        }
        let waiting = &mut self.waiting;
        for (_, mut r) in self.on.extract_if(|id, _| !there.contains(id)) {
            r.hide(renderer, scene);
            waiting.insert(0, r);
        }
    }

    fn next_rider(
        &mut self,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
        car: &SnapshotBus,
    ) -> Option<Rider> {
        if self.on.len() + self.waiting.len() >= FIGURES {
            if let Some(mut r) = self.waiting.pop() {
                r.mount();
                return Some(r);
            }
        }
        let reading = self
            .reading
            .get_or_insert_with(|| rider::read(world, car.bus.id));
        // (one that found nobody is kept: the map has no people to read)
        let ty = reading.get()?.clone()?;
        self.reading = None;
        let who = (ty, car.bus.id);
        let helmets = (self.helmets).get_or_insert_with(|| Helmets::new(renderer, scene));
        let gpu = *(self.gpu_skin)
            .get_or_insert_with(|| super::people::skins_on_gpu(renderer, true));
        Some(Rider::new(world, renderer, scene, helmets, car, who, gpu))
    }
}
