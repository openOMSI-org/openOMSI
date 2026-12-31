//! Who rides openOMSI's bicycle (`omsi_sim::ai_traffic::cyclists`): one of the map's people,
//! hands on the bars and feet on the pedals as the bicycle's meshes stand.

mod helmet;
pub use helmet::Helmets;

use crate::driver::{DriverCar, cached_type, driver_type_in, figure, read_ahead, skin_vertices};
use glam::{Mat4, Vec3};
use omsi_render::{Renderer, Scene};
use omsi_sim::human::{
    Activity, BODY_SLOTS, HumanType, Pose, PoseInput, curl_hands, grip_centres, hand_slot,
    head_slot, skin_from,
};
use std::path::Path;
use std::sync::{Arc, OnceLock};

// `Model/model.cfg` of the bicycle, and where scripts/build-bicycle.py puts its parts
const FRONT: usize = 1;
const PEDAL: [usize; 2] = [5, 6];
const GRIPS: [Vec3; 2] = [
    Vec3::new(-0.2156, 0.1384, 1.1177),
    Vec3::new(0.2156, 0.1384, 1.1177),
];
const TREADS: [Vec3; 2] = [
    Vec3::new(-0.14, -0.1023, 0.457),
    Vec3::new(0.14, -0.1026, 0.167),
];
const GRIP_RADIUS: f32 = 0.026;
/// Where the hips are riding, and standing with a foot on the ground.
const RIDING: Vec3 = Vec3::new(0.0, -0.3, 0.96);
const WAITING: Vec3 = Vec3::new(-0.04, -0.16, 0.9);
/// Where that foot stands.
const GROUND: Vec3 = Vec3::new(-0.24, -0.08, 0.0);
/// Somebody whose legs are shorter than this does not reach the pedals (m).
const LEGS: f32 = 0.72;
/// Below this speed a foot goes down (m/s), in this time (s).
const STOPS: f32 = 0.4;
const FOOT_DOWN: f32 = 0.45;
/// The most the hands are moved onto the bars (m).
const REACH_FIX: f32 = 0.15;

pub struct Rider {
    ty: Arc<HumanType>,
    curled: Vec<(Vec<Vec3>, Vec<Vec3>)>,
    held: [Option<Vec3>; 2],
    fix: [Vec3; 2],
    seed: u32,
    pose: Pose,
    figure: figure::Uploaded,
    /// The helmet's instance and what brings it to the size of the head.
    helmet: Option<(usize, Mat4)>,
    head: Mat4,
    skins: Vec<(Vec<Vec3>, Vec<Vec3>)>,
    on_gpu: bool,
    /// How far the foot is on the ground (0 … 1).
    waits: f32,
    owed: f32,
    settled: bool,
    shown: bool,
}

/// The `pick`th of the map's people who is tall enough and can wear a helmet, else a driver.
fn rider_type(map_dir: &Path, root: &Path, pick: u64) -> Option<Arc<HumanType>> {
    let people = omsi_map::ailists::load_list(&map_dir.join("humans.txt"));
    let n = people.len();
    (0..n.min(12))
        .filter_map(|k| {
            let name = people[(pick as usize).wrapping_mul(7).wrapping_add(k) % n].trim();
            let name = name.replace('\\', "/");
            let name = if name.to_ascii_lowercase().starts_with("humans/") {
                name
            } else {
                format!("Humans/{name}")
            };
            cached_type(&omsi_cfg::resolve_path(root, &name))
        })
        .find(|ty| ty.rig.thigh + ty.rig.shin >= LEGS && helmet::fit(ty).is_some())
        .or_else(|| driver_type_in(map_dir, root, pick))
}

/// Who a worker has read, None inside where the map has nobody.
pub type Reading = Arc<OnceLock<Option<Arc<HumanType>>>>;

/// A worker reads somebody to ride, with their pictures.
pub fn read(world: &crate::World, pick: u64) -> Reading {
    let reading = Reading::default();
    let found = reading.clone();
    read_ahead::read(
        world,
        move |map_dir, root| rider_type(map_dir, root, pick),
        move |ty| drop(found.set(ty)),
    );
    reading
}

impl Rider {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        world: &crate::World,
        renderer: &Renderer,
        scene: &mut Scene,
        helmets: &Helmets,
        v: &impl DriverCar,
        (ty, pick): (Arc<HumanType>, u64),
        gpu: bool,
    ) -> Rider {
        let figure = figure::upload(world, renderer, scene, &ty, v.position());
        let curled = curl_hands(&ty, GRIP_RADIUS);
        let on_gpu = gpu
            && ty.meshes.iter().enumerate().all(|(k, m)| {
                let mut rest = m.data.clone();
                (rest.positions, rest.normals) = curled[k].clone();
                renderer.set_mesh_skin(scene, figure.0[k].0, &rest, &skin_vertices(m))
            });
        Rider {
            curled,
            held: grip_centres(&ty, GRIP_RADIUS),
            fix: [Vec3::ZERO; 2],
            seed: pick as u32,
            pose: Pose::new(pick as u32),
            figure,
            on_gpu,
            helmet: helmet::fit(&ty).map(|fit| {
                (
                    helmets.another(renderer, scene, pick as u32, v.position()),
                    fit,
                )
            }),
            head: Mat4::IDENTITY,
            skins: vec![Default::default(); ty.meshes.len()],
            waits: 0.0,
            owed: 0.0,
            settled: false,
            shown: false,
            ty,
        }
    }

    /// On another bicycle now.
    pub fn mount(&mut self) {
        self.settled = false;
        self.fix = [Vec3::ZERO; 2];
    }

    pub fn hide(&mut self, renderer: &Renderer, scene: &mut Scene) {
        for inst in self
            .figure
            .0
            .iter()
            .map(|m| m.1)
            .chain(self.helmet.map(|h| h.0))
        {
            renderer.set_params(scene, inst, &[], false, &[]);
        }
        self.shown = false;
    }

    fn input(&self, v: &impl DriverCar) -> PoseInput<'static> {
        let on = |mesh: usize, p: Vec3| {
            v.mesh_transform(mesh)
                .unwrap_or(Mat4::IDENTITY)
                .transform_point3(p)
        };
        let down = self.waits * self.waits * (3.0 - 2.0 * self.waits);
        let mut pedals = [0, 1].map(|k| on(PEDAL[k], TREADS[k]));
        pedals[0] = pedals[0].lerp(GROUND, down);
        let knuckles = |side: f32| Vec3::new(0.35 * side, 0.9, -0.2).normalize();
        let palm = |side: f32| Vec3::new(-0.45 * side, -0.05, -0.9).normalize();
        PoseInput {
            activity: Activity::Sit,
            frame: 1,
            seat: Some(RIDING),
            seat_pelvis: Some(RIDING.lerp(WAITING, down)),
            pedals: Some(pedals),
            look: Some(Vec3::new(0.0, 20.0, 1.2)),
            grips: Some([0, 1].map(|k| on(FRONT, GRIPS[k]) + self.fix[k])),
            grip_frames: Some([-1.0, 1.0].map(|side| (knuckles(side), palm(side)))),
            ..Default::default()
        }
    }

    /// Moves the wrists so that the closed fingers are round the bars.
    fn hold_bars(&mut self, v: &impl DriverCar, bones: &[glam::Affine3A], gain: f32) {
        let front = v.mesh_transform(FRONT).unwrap_or(Mat4::IDENTITY);
        for k in 0..2 {
            let (Some(rest), Some(hand)) = (self.held[k], bones.get(hand_slot(k))) else {
                continue;
            };
            let off = front.transform_point3(GRIPS[k]) - hand.transform_point3(rest);
            if off.is_finite() {
                self.fix[k] = (self.fix[k] + off * gain).clamp_length_max(REACH_FIX);
            }
        }
    }

    /// `dt` seconds on, riding at `speed` (m/s), `away` m from the eye.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        v: &impl DriverCar,
        speed: f32,
        dt: f32,
        away: f32,
    ) {
        let every = match away {
            a if a < 12.0 => 0.0,
            a if a < 35.0 => 1.0 / 30.0,
            a if a < 90.0 => 1.0 / 20.0,
            _ => 1.0 / 8.0,
        };
        self.owed += dt;
        if !self.settled {
            self.waits = if speed < STOPS { 1.0 } else { 0.0 };
            for _ in 0..4 {
                self.pose = Pose::new(self.seed);
                let input = self.input(v);
                for _ in 0..60 {
                    self.pose.advance(&self.ty.rig, &input, 1.0 / 30.0);
                }
                let posed = self.pose.bones(&self.ty.rig);
                self.hold_bars(v, &posed.bones, 1.0);
            }
            self.settled = true;
            // (not all of them in the same frame)
            self.owed = (self.seed % 2) as f32 * 0.02;
            self.skin(renderer, scene, v);
        } else if self.owed >= every {
            let dt = std::mem::take(&mut self.owed);
            let step = dt / FOOT_DOWN * if speed < STOPS { 1.0 } else { -1.0 };
            self.waits = (self.waits + step).clamp(0.0, 1.0);
            let input = self.input(v);
            self.pose.advance(&self.ty.rig, &input, dt);
            self.skin(renderer, scene, v);
        }
        let xf = v.body_rotation();
        let person = self.figure.0.iter().map(|m| (m.1, xf));
        for (inst, xf) in person.chain(self.helmet.map(|(h, fit)| (h, xf * self.head * fit))) {
            renderer.set_transform(scene, inst, v.position(), xf);
            if !self.shown {
                renderer.set_params(scene, inst, &[], true, &[]);
            }
        }
        self.shown = true;
    }

    fn skin(&mut self, renderer: &Renderer, scene: &mut Scene, v: &impl DriverCar) {
        let posed = self.pose.bones(&self.ty.rig);
        if !posed.ok {
            return;
        }
        self.hold_bars(v, &posed.bones, 0.2);
        self.head = posed.bones[head_slot()].into();
        if self.on_gpu {
            for &(mesh, _) in &self.figure.0 {
                renderer.pose_skinned_mesh(scene, mesh, &posed.bones, BODY_SLOTS);
            }
            return;
        }
        for (k, m) in self.ty.meshes.iter().enumerate() {
            let (pos, nrm) = &mut self.skins[k];
            skin_from(m, &self.curled[k], &posed.bones, pos, nrm);
            renderer.update_mesh(scene, self.figure.0[k].0, pos, nrm, &m.data.uvs);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hands_and_feet_follow_their_own_parts() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../omsi-cfg/src/builtin");
        let file = root.join(omsi_sim::ai_traffic::cyclists::BICYCLE.replace('\\', "/"));
        let ty = omsi_sim::VehicleType::load_ai(&root, &file).unwrap();
        let name = |i: usize| ty.model.meshes[ty.meshes[i].def_index].file.as_str();
        assert_eq!(
            [FRONT, PEDAL[0], PEDAL[1]].map(name),
            ["front.glb", "pedal_l.glb", "pedal_r.glb"]
        );
    }
}
