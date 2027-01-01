use super::*;
use crate::collision::{CollisionWorld, Obb, obb_ray_hit};
use crate::rigid::Ground;
use glam::{DVec3, Quat, Vec3};

pub const MAX_DROPPOINTS: usize = 1024;
pub const MAX_RAYCAST_RANGE: f64 = 500.0;

pub type RaycastProbe = Arc<dyn Fn(usize, Vec3, Vec3, f32) -> f32 + Send + Sync>;

#[derive(Default)]
pub struct ExtendedScriptHost {
    pub consist_mass_t: Vec<f32>,
    pub mass_writes: Vec<(usize, f32)>,
    pub consist_difflock: Vec<Vec<f32>>,
    pub difflock_writes: Vec<(usize, usize, f32)>,
    pub consist_poses: Vec<(DVec3, Quat)>,
    pub droppoints: hashbrown::HashMap<(usize, i32), (DVec3, Quat)>,
    pub reflections: Vec<[f32; 6]>,
    pub reflection_writes: Vec<usize>,
    pub humans_id_on_path_link: Vec<u32>,
    pub raycast_envir: Option<RaycastProbe>,
    pub ai_boxes: Vec<Obb>,
    pub ff_force: f32,
}

impl ExtendedScriptHost {
    pub(super) fn scratch(&self) -> Self {
        Self {
            consist_mass_t: self.consist_mass_t.clone(),
            consist_difflock: self.consist_difflock.clone(),
            consist_poses: self.consist_poses.clone(),
            droppoints: self.droppoints.clone(),
            reflections: self.reflections.clone(),
            humans_id_on_path_link: self.humans_id_on_path_link.clone(),
            ai_boxes: self.ai_boxes.clone(),
            ff_force: self.ff_force,
            ..Default::default()
        }
    }
}

pub fn raycast_ai_boxes(
    poses: &[(DVec3, Quat)],
    boxes: &[Obb],
    veh: usize,
    local_origin: Vec3,
    local_dir: Vec3,
    range: f32,
) -> f32 {
    if !local_origin.is_finite() || !local_dir.is_finite() || !range.is_finite() || range <= 0.0 {
        return -1.0;
    }
    let Some(&(pos, rot)) = poses.get(veh) else {
        return -1.0;
    };
    let world_dir = rot.mul_vec3(local_dir);
    let len = world_dir.length();
    if !len.is_finite() || len < 1e-6 {
        return -1.0;
    }
    let origin = pos + rot.mul_vec3(local_origin).as_dvec3();
    let dir = (world_dir / len).as_dvec3();
    let mut best = (range as f64).min(MAX_RAYCAST_RANGE);
    let mut hit = false;
    for b in boxes {
        if let Some(t) = obb_ray_hit(b, origin, dir, best, false) {
            best = t;
            hit = true;
        }
    }
    if hit { best as f32 } else { -1.0 }
}

pub fn build_envir_probe(
    poses: Vec<(DVec3, Quat)>,
    collision: Option<Arc<CollisionWorld>>,
    contact: Option<Arc<dyn Ground>>,
    ground: Option<Arc<dyn Fn(f64, f64) -> Option<f64> + Send + Sync>>,
) -> RaycastProbe {
    Arc::new(move |veh, local_origin, local_dir, range| {
        if !local_origin.is_finite() || !local_dir.is_finite() || !range.is_finite() || range <= 0.0
        {
            return -1.0;
        }
        let Some(&(pos, rot)) = poses.get(veh) else {
            return -1.0;
        };
        let world_dir = rot.mul_vec3(local_dir);
        let len = world_dir.length();
        if !len.is_finite() || len < 1e-6 {
            return -1.0;
        }
        let origin = pos + rot.mul_vec3(local_origin).as_dvec3();
        let dir = (world_dir / len).as_dvec3();
        let mut best = (range as f64).min(MAX_RAYCAST_RANGE);
        let mut hit = false;
        if let Some(cw) = collision.as_deref() {
            if let Some(t) = cw.ray_distance(origin, dir, best) {
                best = t;
                hit = true;
            }
        }
        if let Some(t) = march_ground(origin, dir, best, contact.as_deref(), ground.as_deref()) {
            best = t;
            hit = true;
        }
        if hit { best as f32 } else { -1.0 }
    })
}

fn march_ground(
    origin: DVec3,
    dir: DVec3,
    max_t: f64,
    contact: Option<&dyn Ground>,
    ground: Option<&(dyn Fn(f64, f64) -> Option<f64> + Send + Sync)>,
) -> Option<f64> {
    if contact.is_none() && ground.is_none() {
        return None;
    }
    let session = contact.map(|c| c.session());
    let sample = |t: f64| -> (Option<f64>, Option<f64>) {
        let p = origin + dir * t;
        match &session {
            Some(s) => {
                let pr = s(p.x, p.y, p.z + 0.5);
                (pr.below.map(|h| p.z - h), pr.above.map(|h| h - p.z))
            }
            None => {
                let h = ground.and_then(|g| g(p.x, p.y));
                (h.map(|z| p.z - z), None)
            }
        }
    };
    let refine = |mut lo: f64, mut hi: f64, upper: bool| -> f64 {
        for _ in 0..6 {
            let mid = 0.5 * (lo + hi);
            let (below, above) = sample(mid);
            let gap = if upper { above } else { below };
            if gap.is_some_and(|g| g <= 0.0) {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        hi
    };
    let mut t0 = 0.0;
    let mut prev = sample(0.0);
    for _ in 0..320 {
        if t0 >= max_t {
            break;
        }
        let step = if t0 < 20.0 {
            0.5
        } else if t0 < 100.0 {
            1.0
        } else {
            2.0
        };
        let t1 = (t0 + step).min(max_t);
        let cur = sample(t1);
        if prev.0.is_some_and(|g| g > 0.0) && cur.0.is_some_and(|g| g <= 0.0) {
            return Some(refine(t0, t1, false));
        }
        if dir.z > 0.0 && prev.1.is_some_and(|g| g > 0.0) && cur.1.is_some_and(|g| g <= 0.0) {
            return Some(refine(t0, t1, true));
        }
        t0 = t1;
        prev = cur;
    }
    None
}

impl VehicleHost {
    pub(super) fn extended_callback(&mut self, cb: Cb, stacks: &mut Stacks) {
        match cb {
            Cb::GetMass => {
                let veh = arg_idx(stacks.pop());
                let mass = self
                    .extended
                    .consist_mass_t
                    .get(veh)
                    .copied()
                    .unwrap_or(0.0);
                stacks.push(mass);
            }
            Cb::SetMass => {
                let mass_t = stacks.pop();
                let veh = arg_idx(stacks.pop());
                if mass_t.is_finite() {
                    if let Some(slot) = self.extended.consist_mass_t.get_mut(veh) {
                        let clamped = mass_t.clamp(0.1, 500.0);
                        *slot = clamped;
                        self.extended.mass_writes.push((veh, clamped));
                    }
                }
            }
            Cb::GetDifflock => {
                let axle = arg_idx(stacks.pop());
                let veh = arg_idx(stacks.pop());
                let lock = self
                    .extended
                    .consist_difflock
                    .get(veh)
                    .and_then(|a| a.get(axle))
                    .copied()
                    .unwrap_or(0.0);
                stacks.push(lock);
            }
            Cb::SetDifflock => {
                let lock = stacks.pop();
                let axle = arg_idx(stacks.pop());
                let veh = arg_idx(stacks.pop());
                if lock.is_finite() {
                    if let Some(slot) = self
                        .extended
                        .consist_difflock
                        .get_mut(veh)
                        .and_then(|a| a.get_mut(axle))
                    {
                        let clamped = lock.clamp(0.0, 1.0);
                        *slot = clamped;
                        self.extended.difflock_writes.push((veh, axle, clamped));
                    }
                }
            }
            Cb::RaycastEnvir => {
                let range = stacks.pop();
                let dz = stacks.pop();
                let dy = stacks.pop();
                let dx = stacks.pop();
                let oz = stacks.pop();
                let oy = stacks.pop();
                let ox = stacks.pop();
                let veh = arg_idx(stacks.pop());
                let dist = self.extended.raycast_envir.as_ref().map_or(-1.0, |f| {
                    f(veh, Vec3::new(ox, oy, oz), Vec3::new(dx, dy, dz), range)
                });
                stacks.push(dist);
            }
            Cb::RaycastAi => {
                let range = stacks.pop();
                let dz = stacks.pop();
                let dy = stacks.pop();
                let dx = stacks.pop();
                let oz = stacks.pop();
                let oy = stacks.pop();
                let ox = stacks.pop();
                let veh = arg_idx(stacks.pop());
                let dist = raycast_ai_boxes(
                    &self.extended.consist_poses,
                    &self.extended.ai_boxes,
                    veh,
                    Vec3::new(ox, oy, oz),
                    Vec3::new(dx, dy, dz),
                    range,
                );
                stacks.push(dist);
            }
            Cb::SetDroppoint => {
                let id = arg_i32(stacks.pop());
                let veh = arg_idx(stacks.pop());
                if let Some(&pose) = self.extended.consist_poses.get(veh) {
                    let key = (veh, id);
                    if self.extended.droppoints.contains_key(&key)
                        || self.extended.droppoints.len() < MAX_DROPPOINTS
                    {
                        self.extended.droppoints.insert(key, pose);
                    }
                }
            }
            Cb::GetDroppoint => {
                let id = arg_i32(stacks.pop());
                let veh = arg_idx(stacks.pop());
                match (
                    self.extended.droppoints.get(&(veh, id)),
                    self.extended.consist_poses.get(veh),
                ) {
                    (Some(&(saved_pos, saved_rot)), Some(&(cur_pos, cur_rot))) => {
                        let inv = cur_rot.inverse();
                        let rel_pos = inv.mul_vec3((saved_pos - cur_pos).as_vec3());
                        let (rz, rx, ry) = (inv * saved_rot).to_euler(glam::EulerRot::ZXY);
                        stacks.reg[0] = rel_pos.x;
                        stacks.reg[1] = rel_pos.y;
                        stacks.reg[2] = rel_pos.z;
                        stacks.reg[3] = rx;
                        stacks.reg[4] = ry;
                        stacks.reg[5] = rz;
                    }
                    _ => stacks.reg[0..6].fill(0.0),
                }
            }
            Cb::GetReflection => {
                let id = arg_i32(stacks.pop());
                match usize::try_from(id)
                    .ok()
                    .and_then(|i| self.extended.reflections.get(i))
                {
                    Some(cam) => {
                        stacks.reg[0] = id as f32;
                        stacks.reg[1..7].copy_from_slice(cam);
                    }
                    None => {
                        stacks.reg[0] = -1.0;
                        stacks.reg[1..7].fill(0.0);
                    }
                }
            }
            Cb::SetReflection => {
                let fov = stacks.pop();
                let tilt = stacks.pop();
                let turn = stacks.pop();
                let up = stacks.pop();
                let along = stacks.pop();
                let across = stacks.pop();
                let id = arg_idx(stacks.pop());
                if [across, along, up, turn, tilt, fov]
                    .into_iter()
                    .all(f32::is_finite)
                {
                    if let Some(cam) = self.extended.reflections.get_mut(id) {
                        *cam = [across, along, up, turn, tilt, fov.clamp(8.0, 110.0)];
                        if !self.extended.reflection_writes.contains(&id) {
                            self.extended.reflection_writes.push(id);
                        }
                    }
                }
            }
            Cb::GetHumanIdOnPathLink => {
                let i = arg_idx(stacks.pop());
                stacks.push(
                    self.extended
                        .humans_id_on_path_link
                        .get(i)
                        .copied()
                        .unwrap_or(0) as f32,
                );
            }
            _ => unreachable!("not an extended callback: {cb:?}"),
        }
    }
}

#[cfg(test)]
#[path = "extended_tests.rs"]
mod extended_tests;
