//! The animals of the street as drawn (`omsi_animals`): meshes and pictures made when the
//! first animal shows, a fixed set of instances an animal, hidden and kept for the next.

use crate::World;
use glam::{DVec2, DVec3, Mat4};
use omsi_animals::pets::{self, Pets, Stroller};
use omsi_animals::pigeons::{self, Pigeons};
use omsi_animals::sky::{self, Sky};
use omsi_animals::{Air, Danger, Figure, Moment, Surroundings, Wardrobe};
use omsi_render::{AlphaMode, MaterialId, MeshId, Renderer, Scene};
use omsi_sim::traffic::{LaneKind, Network};

/// Seconds between two looks at how built-up the place is.
const PLACE_EVERY: f32 = 5.0;
/// Seconds from one step of the animals to the next, however many pictures are drawn.
const STEP: f32 = 1.0 / 250.0;
/// Seconds between two looks at what is near them.
const LOOK_EVERY: f32 = 0.1;

struct Map<'a> {
    world: &'a World,
    net: Option<&'a Network>,
    houses: omsi_geometry::HousesAround<'a>,
}

impl Surroundings for Map<'_> {
    fn floor(&self, at: DVec2, near: f64) -> Option<f64> {
        self.world.walk_height_near(at.x, at.y, near)
    }

    fn covered(&self, p: DVec3) -> bool {
        self.houses.covers(p)
    }

    fn pavement(&self, p: DVec3) -> bool {
        self.beside(LaneKind::Sidewalk, p)
            .is_some_and(|far| far < 2.5)
    }

    fn off_road(&self, p: DVec3) -> bool {
        let clear = |kind| self.beside(kind, p).is_none_or(|far| far > 0.6);
        clear(LaneKind::Street) && clear(LaneKind::Rail)
    }
}

impl Map<'_> {
    /// How far outside the nearest lane of its kind `p` is (m).
    fn beside(&self, kind: LaneKind, p: DVec3) -> Option<f64> {
        let net = self.net?;
        let (lane, _, far) = net.nearest_lane_near(p, kind)?;
        Some(far - f64::from(net.lanes[lane].width) * 0.5)
    }
}

/// What the animals are told of the game.
pub struct Around<'a> {
    pub world: &'a World,
    pub net: Option<&'a Network>,
    pub eye: DVec3,
    /// The weather and the sun; how built-up it is is looked up here.
    pub air: Air,
    pub pigeons: bool,
    /// Who may have a dog; none, and no cats either, with the setting off.
    pub strollers: Option<&'a [Stroller]>,
    /// The day of the year for the birds in the sky; none with the setting off.
    pub sky: Option<i32>,
}

#[derive(Default)]
pub struct Animals {
    /// The scene the instances are in (`Scene::serial`).
    scene: u64,
    pigeons: Pigeons,
    pets: Pets,
    sky: Sky,
    urban: Option<f32>,
    looked: f32,
    waited: f32,
    /// Until the next look at the dangers.
    look: f32,
    dangers: Vec<Danger>,
    birds: Troupe<{ pigeons::PARTS }>,
    four_legged: Troupe<{ pets::PARTS }>,
    high: Troupe<{ sky::PARTS }>,
}

impl Animals {
    /// The time the animals are behind, once it is worth a step; a pause is answered at once.
    pub fn due(&mut self, dt: f32) -> Option<f32> {
        if dt <= 0.0 {
            return Some(0.0);
        }
        self.waited += dt;
        (self.waited >= STEP).then(|| std::mem::take(&mut self.waited))
    }

    /// The list of dangers, emptied to be filled again, when it is time for that.
    pub fn look(&mut self, dt: f32) -> Option<&mut Vec<Danger>> {
        self.look -= dt;
        if self.look > 0.0 {
            return None;
        }
        self.look = LOOK_EVERY;
        self.dangers.clear();
        Some(&mut self.dangers)
    }

    /// The animals `dt` seconds on, and their places in the scene.
    pub fn step(&mut self, dt: f32, a: &Around, renderer: &Renderer, scene: &mut Scene) {
        if self.scene != scene.serial {
            *self = Animals {
                scene: scene.serial,
                dangers: std::mem::take(&mut self.dangers),
                ..Default::default()
            };
        }
        let any = a.pigeons || a.strollers.is_some() || a.sky.is_some();
        let shown = !self.pigeons.is_empty() || !self.pets.is_empty() || !self.sky.is_empty();
        if !any && !shown {
            return;
        }
        if !a.pigeons {
            self.pigeons = Pigeons::default();
        }
        if a.strollers.is_none() && !self.pets.is_empty() {
            self.pets = Pets::default();
        }
        if a.sky.is_none() && !self.sky.is_empty() {
            self.sky = Sky::default();
        }
        if any && dt > 0.0 {
            self.live(dt, a);
        }
        self.birds
            .draw(self.pigeons.figures(), pigeons::wardrobe, renderer, scene);
        self.four_legged
            .draw(self.pets.figures(), pets::wardrobe, renderer, scene);
        self.high
            .draw(self.sky.figures(), sky::model::wardrobe, renderer, scene);
    }

    fn live(&mut self, dt: f32, a: &Around) {
        self.looked -= dt;
        let urban = match self.urban {
            Some(u) if self.looked > 0.0 => u,
            _ => {
                self.looked = PLACE_EVERY;
                *self.urban.insert(a.world.sound_place(a.eye).urban)
            }
        };
        let air = Air { urban, ..a.air };
        let data = a.world.data.peek();
        let map = Map {
            world: a.world,
            net: a.net,
            houses: crate::sound_probe::houses(&data.ground, a.eye),
        };
        if let Some(strollers) = a.strollers {
            let moment = Moment {
                dt,
                eye: a.eye,
                dangers: &self.dangers,
            };
            let cats = pets::cats_wanted(air);
            self.pets.step(&moment, &map, strollers, cats);
        }
        if let Some(day) = a.sky {
            let moment = Moment {
                dt,
                eye: a.eye,
                dangers: &[],
            };
            self.sky.step(&moment, &map, day, air);
        }
        if a.pigeons {
            let without_pets = self.dangers.len();
            self.dangers.extend(self.pets.dangers());
            let moment = Moment {
                dt,
                eye: a.eye,
                dangers: &self.dangers,
            };
            self.pigeons.step(&moment, &map, pigeons::wanted(air));
            self.dangers.truncate(without_pets);
        }
        if omsi_cfg::flags::OMSI_DEBUG_ANIMALS.is_set()
            && (self.looked + dt).floor() > self.looked.floor()
        {
            for b in self.pigeons.birds() {
                let flying = if b.flying() { ", flying" } else { "" };
                log::info!("animals: a pigeon at {:.1}{flying}", b.at);
            }
            for f in self.pets.figures() {
                let kind = if f.look < pets::model::DOGS {
                    "dog"
                } else {
                    "cat"
                };
                log::info!("animals: a {kind} at {:.1}", f.at);
            }
            for f in self.sky.figures() {
                let kind = sky::model::KINDS[f.look];
                log::info!("animals: a {kind:?} at {:.1}", f.at);
            }
        }
    }
}

/// Instances of one animal: each part's, and whether it is shown.
type Drawn<const PARTS: usize> = [(usize, bool); PARTS];

struct Kit<const PARTS: usize> {
    /// Each look's meshes and material.
    looks: Vec<([MeshId; PARTS], MaterialId)>,
    spare: Vec<Vec<Drawn<PARTS>>>,
    detail: f32,
}

/// The animals of one kind as drawn.
struct Troupe<const PARTS: usize> {
    kit: Option<Kit<PARTS>>,
    /// The instances shown, each with its look.
    drawn: Vec<(usize, Drawn<PARTS>)>,
}

impl<const PARTS: usize> Default for Troupe<PARTS> {
    fn default() -> Self {
        Troupe {
            kit: None,
            drawn: Vec::new(),
        }
    }
}

impl<const PARTS: usize> Troupe<PARTS> {
    fn draw(
        &mut self,
        figures: impl Iterator<Item = Figure<PARTS>>,
        wardrobe: impl FnOnce() -> Wardrobe,
        renderer: &Renderer,
        scene: &mut Scene,
    ) {
        let mut figures = figures.peekable();
        if figures.peek().is_none() && self.drawn.is_empty() {
            return;
        }
        let kit = self
            .kit
            .get_or_insert_with(|| Kit::new(&wardrobe(), renderer, scene));
        let mut kept = 0;
        for f in figures {
            if kept == self.drawn.len() {
                self.drawn.push((f.look, kit.take(renderer, scene, f.look)));
            } else if self.drawn[kept].0 != f.look {
                let next = (f.look, kit.take(renderer, scene, f.look));
                let (look, other) = std::mem::replace(&mut self.drawn[kept], next);
                kit.put_back(renderer, scene, look, other);
            }
            for ((i, shown), part) in self.drawn[kept].1.iter_mut().zip(f.parts) {
                if let Some(xf) = part {
                    renderer.set_transform(scene, *i, f.at, xf);
                }
                if *shown != part.is_some() {
                    *shown = part.is_some();
                    renderer.set_params(scene, *i, &[], *shown, &[]);
                }
            }
            kept += 1;
        }
        for (look, drawn) in self.drawn.drain(kept..) {
            kit.put_back(renderer, scene, look, drawn);
        }
    }
}

impl<const PARTS: usize> Kit<PARTS> {
    fn new(w: &Wardrobe, renderer: &Renderer, scene: &mut Scene) -> Self {
        let models: Vec<[MeshId; PARTS]> = w
            .models
            .iter()
            .map(|m| std::array::from_fn(|i| renderer.add_mesh(scene, &m[i])))
            .collect();
        let looks: Vec<_> = w
            .looks
            .iter()
            .map(|(model, rgba)| {
                let picture = omsi_texture::Image {
                    width: w.picture,
                    height: w.picture,
                    rgba: rgba.clone(),
                    has_alpha: false,
                };
                let texture = renderer.add_texture(scene, &picture, true);
                let material =
                    renderer.add_material(scene, Some(texture), AlphaMode::Opaque, [1.0; 4], false);
                (models[*model], material)
            })
            .collect();
        Kit {
            spare: vec![Vec::new(); looks.len()],
            detail: w.detail,
            looks,
        }
    }

    fn take(&mut self, renderer: &Renderer, scene: &mut Scene, look: usize) -> Drawn<PARTS> {
        if let Some(drawn) = self.spare[look].pop() {
            return drawn;
        }
        let (meshes, material) = self.looks[look];
        meshes.map(|mesh| {
            let material = vec![material];
            let i = renderer.add_instance(scene, mesh, DVec3::ZERO, Mat4::IDENTITY, material);
            renderer.set_object_culling(scene, i, 0.4, self.detail, false);
            renderer.set_params(scene, i, &[], false, &[]);
            (i, false)
        })
    }

    fn put_back(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        look: usize,
        mut drawn: Drawn<PARTS>,
    ) {
        for (i, shown) in &mut drawn {
            if std::mem::take(shown) {
                renderer.set_params(scene, *i, &[], false, &[]);
            }
        }
        self.spare[look].push(drawn);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps(fps: u16) -> Vec<f32> {
        let mut animals = Animals::default();
        let frame = 1.0 / f32::from(fps);
        (0..fps).filter_map(|_| animals.due(frame)).collect()
    }

    #[test]
    fn more_pictures_a_second_make_no_more_steps_and_lose_no_time() {
        for fps in [30, 60, 144, 240] {
            assert_eq!(steps(fps).len(), usize::from(fps));
        }
        for fps in [500, 1300, 3000] {
            let all = steps(fps);
            assert!((150..=251).contains(&all.len()), "{fps}: {}", all.len());
            assert!((all.iter().sum::<f32>() - 1.0).abs() < 0.01, "{fps}");
        }
        assert_eq!(Animals::default().due(0.0), Some(0.0), "a pause");
    }

    #[test]
    fn what_is_near_is_gathered_ten_times_a_second() {
        let mut animals = Animals::default();
        let looks = (0..600).filter(|_| animals.look(0.005).is_some()).count();
        assert!((27..=31).contains(&looks), "{looks}");
    }
}
