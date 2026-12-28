//! Wheels that rub along a kerb: the marks it leaves on the tyre or the rim.

use super::*;
use crate::rigid::GroundProbe;
use omsi_geometry::damage::Scuff;

/// The arc drawn at once (rad), and the most arcs a wheel takes.
const ARC: f32 = 1.1;
const MOST: u32 = 14;

/// A scuff on one wheel's mesh (in the mesh's own frame).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VehicleScuff {
    pub mesh: usize,
    pub scuff: Scuff,
}

/// A wheel of the model, in its mesh's frame, and the rubbing it is at.
#[derive(Debug, Clone)]
pub(super) struct Wheel {
    mesh: usize,
    centre: Vec3,
    outward: Vec3,
    radius: f32,
    marks: u32,
    rub: Option<Rub>,
}

#[derive(Debug, Clone, Copy)]
struct Rub {
    from: f32,
    sweep: f32,
    /// How near the axis the kerb's edge came.
    reach: f32,
    idle: f32,
}

/// The wheels of a body that show an outer side: one mesh a wheel.
fn wheels_of(ty: &VehicleType, mesh_transforms: &[Mat4]) -> Vec<Wheel> {
    let wheel = |mesh: usize| {
        let data = ty.mesh_data(mesh)?;
        let &(lo, hi) = ty.mesh_boxes.get(mesh)?;
        let in_body = *mesh_transforms.get(mesh)?;
        let middle = (lo + hi) * 0.5;
        let side = in_body.transform_point3(middle).x;
        let out = in_body.inverse().transform_vector3(Vec3::X * side.signum());
        // (a steered wheel stands turned: its axis is the mesh's nearest)
        let outward = Vec3::from_array(std::array::from_fn(|k| {
            let main = out.abs().max_position() == k;
            if main { out[k].signum() } else { 0.0 }
        }));
        let from_axis = |p: Vec3| (p - middle).reject_from_normalized(outward).length();
        let radius = data
            .positions
            .iter()
            .map(|p| from_axis(*p))
            .fold(0.0, f32::max);
        let face = data
            .positions
            .iter()
            .filter(|p| from_axis(**p) > 0.75 * radius)
            .map(|p| (*p - middle).dot(outward))
            .fold(0.0, f32::max);
        // (both wheels of an axle in one mesh have no outer side of their own)
        (side.abs() > 0.5 && (0.2..0.8).contains(&radius) && face < 0.6).then_some(Wheel {
            mesh,
            centre: middle + outward * face,
            outward,
            radius,
            marks: 0,
            rub: None,
        })
    };
    (0..ty.meshes.len())
        .filter(|&mesh| is_wheel(ty, mesh))
        .filter_map(wheel)
        .collect()
}

impl Wheel {
    /// How near its axis a kerb's edge rubs the outer side, the wheel standing at `at`
    /// (its mesh's transform, from `position`): the ground is higher there than under it.
    fn kerb(
        &self,
        position: DVec3,
        at: &Mat4,
        ground: &dyn Fn(f64, f64, f64) -> GroundProbe,
    ) -> Option<f32> {
        let face = position + at.transform_point3(self.centre).as_dvec3();
        let mut out = at.transform_vector3(self.outward).as_dvec3();
        out.z = 0.0;
        let out = out.normalize_or_zero();
        let height = |inside: f64| {
            let p = face - out * inside;
            ground(p.x, p.y, face.z).below
        };
        let edge = height(0.01)?;
        let road = height(0.13)?;
        let reach = (face.z - edge) as f32;
        (edge - road > 0.05 && reach < 0.95 * self.radius).then_some(reach)
    }

    /// One step of the wheel at `at`, a kerb at its side `reach` from its axis (None: none).
    /// The scuff that is done with, if any.
    fn roll(&mut self, at: &Mat4, reach: Option<f32>, dt: f32, seed: u32) -> Option<VehicleScuff> {
        if let Some(reach) = reach {
            let down = at.inverse().transform_vector3(-Vec3::Z);
            let angle = Scuff::angle(self.outward, down);
            let rub = self.rub.get_or_insert(Rub {
                from: angle,
                sweep: 0.0,
                reach,
                idle: 0.0,
            });
            let turned = angle - rub.from - rub.sweep;
            rub.sweep += turned - (turned / std::f32::consts::TAU).round() * std::f32::consts::TAU;
            rub.reach = rub.reach.min(reach);
            rub.idle = 0.0;
            if rub.sweep.abs() < ARC {
                return None;
            }
        } else {
            let rub = self.rub.as_mut()?;
            rub.idle += dt;
            if rub.idle < 0.2 {
                return None;
            }
        }
        let rub = self.rub.take()?;
        if rub.sweep.abs() * self.radius < 0.05 || self.marks >= MOST {
            return None;
        }
        self.marks += 1;
        let reach = rub.reach / self.radius;
        let rim = reach < 0.68;
        Some(VehicleScuff {
            mesh: self.mesh,
            scuff: Scuff {
                centre: self.centre,
                outward: self.outward,
                radius: self.radius * if rim { 0.61 } else { reach.clamp(0.72, 0.9) },
                from: rub.from,
                sweep: rub.sweep.clamp(-2.0 * ARC, 2.0 * ARC),
                rim,
                seed,
            },
        })
    }
}

impl VehicleInstance {
    /// The driven vehicle's wheels, its rear section's too, marked where they roll along
    /// a kerb.
    pub(in crate::vehicle) fn scuff_wheels(&mut self, dt: f32) {
        let Some(contact) = self.contact.clone().filter(|_| self.rigid.is_some()) else {
            return;
        };
        if !self.damage_on() || self.on_rails() || self.physics.speed.abs() < 0.3 {
            return;
        }
        let ground = contact.session();
        for part in 0..=self.trailers.len() {
            let mut wheels = match part.checked_sub(1) {
                None => self.damage.wheels.take(),
                Some(k) => self.trailers[k].damage.wheels.take(),
            }
            .unwrap_or_else(|| match part.checked_sub(1) {
                None => wheels_of(&self.ty, &self.mesh_transforms),
                Some(k) => wheels_of(&self.trailers[k].ty, &self.trailers[k].mesh_transforms),
            });
            let (ty, position) = self.part_body(part);
            let wanted = ty.def.damage.scratches && !ty.def.damage.off;
            let mut scuffs = Vec::new();
            for wheel in wheels.iter_mut().filter(|_| wanted) {
                let at = self.part_mesh_transform(part, wheel.mesh);
                let reach = wheel.kerb(position, &at, &*ground);
                let seed = (wheel.mesh as u32 + 1).wrapping_mul(0x9e37_79b1) ^ wheel.marks;
                scuffs.extend(wheel.roll(&at, reach, dt, seed));
            }
            let (damage, marks) = match part.checked_sub(1) {
                None => (&mut self.damage, &mut self.marks),
                Some(k) => {
                    let t = &mut self.trailers[k];
                    (&mut t.damage, &mut t.marks)
                }
            };
            damage.scuffed |= !scuffs.is_empty();
            damage.wheels = Some(wheels);
            marks.extend(scuffs.into_iter().map(BodyMark::Scuff));
        }
    }
}
