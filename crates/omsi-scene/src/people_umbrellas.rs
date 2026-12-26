//! People's umbrellas as drawn (`omsi_sim::human::carried::umbrella`): one shaft and one
//! canopy mesh for everybody, a canopy material a cloth, and two instances a person, kept
//! for the next when somebody goes. Whether a roof keeps the rain off somebody is looked up
//! here too: only the scene knows the roofs.

use crate::World;
use glam::{Affine3A, DVec3, Mat4};
use omsi_render::{AlphaMode, MaterialId, MeshId, Renderer, Scene};
use omsi_sim::human::carried::umbrella::{self, CLOTHS, Held, Weather};
use omsi_sim::human::{HumanType, SLOTS};
use omsi_sim::people::Place;
use omsi_sim::people::cabin::BusNow;
use omsi_sim::view_events::PersonFrame;

/// The handle, the metal, and the ribs' tips.
const HANDLE: [f32; 4] = [0.03, 0.022, 0.018, 1.0];
const METAL: [f32; 4] = [0.32, 0.33, 0.35, 1.0];

/// How near a bus's door (m, on the ground) an umbrella is folded.
const AT_DOOR: f32 = 1.25;

/// Whether somebody is under a roof, looked at again when they have moved or after a while.
#[derive(Default)]
pub struct Cover {
    seen: Option<(DVec3, f32)>,
    roof: bool,
}

impl Cover {
    /// `looks`: how many may still be looked at in this frame.
    fn look(&mut self, world: &World, p: &PersonFrame, dt: f32, looks: &mut u32) {
        let old = match &mut self.seen {
            Some((at, age)) => {
                *age += dt;
                let moved = (*at - p.position).truncate().length_squared();
                moved > 0.45 * 0.45 || *age > 5.0
            }
            None => true,
        };
        if old && *looks > 0 {
            *looks -= 1;
            // (not known yet: asked again in a moment)
            if let Some(roof) = crate::camera_arm::sheltered(world, p.position) {
                self.seen = Some((p.position, 0.0));
                self.roof = roof;
            }
        }
    }
}

/// Somebody's umbrella: its pose, their cover and its instances (shaft, canopy).
#[derive(Default)]
pub struct Umbrella {
    pub held: Held,
    cover: Cover,
    weather: Option<Weather>,
    drawn: Option<[usize; 2]>,
    /// The cloth of `drawn`: its person may be called by another id since.
    cloth: usize,
    shown: bool,
}

impl Umbrella {
    /// Whether the rain reaches person `p`, for the next poses. `rain`:
    /// `PeopleFrame::umbrellas`; `looks`: how many roofs may still be looked for in this
    /// frame (in a crowded terminal they would add up).
    pub fn look(
        &mut self,
        world: &World,
        rain: Option<bool>,
        buses: &[BusNow],
        p: &PersonFrame,
        dt: f32,
        looks: &mut u32,
    ) {
        self.weather = rain.map(|rain| {
            let inside = matches!(p.place, Place::Bus(..));
            let mine = rain && !inside && umbrella::owns(p.id, p.carry);
            if mine {
                self.cover.look(world, p, dt, looks);
            }
            let covered = inside || mine && (self.cover.roof || at_a_door(buses, p.position));
            Weather { rain, covered }
        });
    }

    /// The instances drawn now and where each is in the body's frame.
    pub(crate) fn parts(&self) -> impl Iterator<Item = (usize, Mat4)> + '_ {
        let drawn = self.drawn.filter(|_| self.shown);
        let local = [self.held.shaft, self.held.canopy];
        drawn
            .into_iter()
            .flat_map(move |d| d.into_iter().zip(local))
    }

    /// Pose person `p`'s umbrella and the arm that holds it.
    pub fn pose(
        &mut self,
        p: &PersonFrame,
        ty: &HumanType,
        bones: &mut [Affine3A; SLOTS],
        dt: f32,
    ) {
        match self.weather {
            Some(weather) => umbrella::pose(p, ty, bones, &mut self.held, weather, dt),
            None => self.held = Held::default(),
        }
    }
}

/// Somebody is at the door of a bus that stands: the umbrella does not go through it open.
fn at_a_door(buses: &[BusNow], at: DVec3) -> bool {
    buses.iter().any(|b| {
        if b.speed.abs() > 0.5 || (b.pos - at).length_squared() > 30.0 * 30.0 {
            return false;
        }
        let l = b.to_local(at).truncate();
        let near = |d: glam::Vec3| (d.truncate() - l).length_squared() < AT_DOOR * AT_DOOR;
        let doors = b.cabin.entries.iter().chain(&b.cabin.exits);
        doors.into_iter().any(|d| near(d.outside))
    })
}

/// The meshes and materials, made when first needed, and the instances of people gone, by
/// cloth.
#[derive(Default)]
pub struct Umbrellas {
    meshes: Option<[MeshId; 2]>,
    shaft: Vec<MaterialId>,
    cloths: Vec<Vec<MaterialId>>,
    spare: Vec<Vec<[usize; 2]>>,
}

impl Umbrellas {
    fn take(&mut self, renderer: &Renderer, scene: &mut Scene, cloth: usize) -> [usize; 2] {
        let plain = |scene: &mut Scene, c: [f32; 4]| {
            renderer.add_material(scene, None, AlphaMode::Opaque, c, false)
        };
        let meshes = match self.meshes {
            Some(m) => m,
            None => {
                self.shaft = vec![plain(scene, HANDLE), plain(scene, METAL)];
                for (c, other) in CLOTHS {
                    let [a, b] =
                        [c, other.unwrap_or(c)].map(|c| plain(scene, [c[0], c[1], c[2], 1.0]));
                    self.cloths.push(vec![a, b]);
                }
                self.spare.resize_with(CLOTHS.len(), Vec::new);
                *self.meshes.insert([
                    renderer.add_mesh(scene, &umbrella::shaft_mesh()),
                    renderer.add_mesh(scene, &umbrella::canopy_mesh()),
                ])
            }
        };
        if let Some(drawn) = self.spare[cloth].pop() {
            return drawn;
        }
        let mut add = |mesh, mats: &Vec<MaterialId>| {
            let i = renderer.add_instance(scene, mesh, DVec3::ZERO, Mat4::IDENTITY, mats.clone());
            renderer.set_object_culling(scene, i, 0.6, 1.0, false);
            i
        };
        [
            add(meshes[0], &self.shaft),
            add(meshes[1], &self.cloths[cloth]),
        ]
    }

    /// Somebody has gone: theirs hidden (`hidden`) and kept for the next person.
    pub fn give_back(&mut self, u: &mut Umbrella, hidden: &mut Vec<usize>) {
        if let Some(drawn) = u.drawn.take() {
            hidden.extend(drawn);
            self.spare[u.cloth].push(drawn);
        }
        *u = Umbrella::default();
    }

    /// Draw person `p`'s umbrella where the pose put it, the body drawn at `at` turned by
    /// `xf`.
    #[allow(clippy::too_many_arguments)]
    pub fn place(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        p: &PersonFrame,
        u: &mut Umbrella,
        at: DVec3,
        xf: Mat4,
        interior: f32,
        hidden: &mut Vec<usize>,
    ) {
        let show = u.held.show;
        if u.drawn.is_none() {
            if !show {
                return;
            }
            u.cloth = umbrella::cloth(p.id);
            let drawn = self.take(renderer, scene, u.cloth);
            hidden.retain(|h| !drawn.contains(h));
            u.drawn = Some(drawn);
            u.shown = false;
        }
        let Some(drawn) = u.drawn else { return };
        if show {
            for (inst, local) in drawn.into_iter().zip([u.held.shaft, u.held.canopy]) {
                renderer.set_transform(scene, inst, at, xf * local);
                renderer.set_interior(scene, inst, interior);
            }
        }
        if show != u.shown {
            for inst in drawn {
                renderer.set_params(scene, inst, &[], show, &[]);
            }
            u.shown = show;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_umbrella_goes_back_among_those_of_its_cloth_whatever_its_person_is_called_now() {
        let mut all = Umbrellas::default();
        all.spare.resize_with(CLOTHS.len(), Vec::new);
        let mut one = Umbrella {
            drawn: Some([7, 8]),
            cloth: 2,
            ..Default::default()
        };
        let mut hidden = Vec::new();
        all.give_back(&mut one, &mut hidden);
        assert_eq!(all.spare[2], [[7, 8]]);
        assert_eq!(hidden, [7, 8]);
    }
}
