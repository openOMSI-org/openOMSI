//! The blue lights of the police cars on a call (`omsi_sim::ai_traffic::police`): lent to a car
//! while none of its own shine.

use glam::{DVec3, Vec3};
use omsi_render::{Corona, PointLight};
use omsi_sim::{VehicleInstance, VehicleType};

const BLUE: [f32; 3] = [0.04, 0.16, 1.0];
/// The middle of a flash, seen against a bright sky.
const CORE: [f32; 3] = [0.45, 0.65, 1.0];
/// Turns of a lamp's mirror in a second.
const TURNS: f32 = 2.0;
/// A car whose own blue lights shone this lately (s) has them on: they flash too.
const OWN_DARK: f32 = 1.0;
/// Above this darkness the lamps light the street.
const DARK: f32 = 0.3;

struct Car {
    id: u64,
    lamps: Vec<Vec3>,
    own_seen: f32,
}

#[derive(Default)]
pub struct Beacons {
    cars: Vec<Car>,
}

fn is_blue([r, g, b]: [f32; 3]) -> bool {
    b > 0.0 && r < 0.5 * b && g < 0.65 * b
}

/// Where the car's blue lamps are, in its own frame: its blue lights on the roof, else its
/// blue light's mesh, else two on the middle of its roof.
fn lamps(ty: &VehicleType) -> Vec<Vec3> {
    let [_, _, height, x, y, z] = ty.body_box().unwrap_or([1.8, 4.5, 1.5, 0.0, 0.0, 0.75]);
    let roof = z + 0.5 * height;
    let mut own: Vec<Vec3> = Vec::new();
    for m in &ty.model.meshes {
        let one = m.light_enh.iter().map(|l| (l.pos, l.color));
        let two = m.light_enh_2.iter().map(|l| (l.pos, l.color));
        for (pos, color) in one.chain(two) {
            let pos = Vec3::from(pos);
            if is_blue(color) && pos.z > 0.6 * roof && own.iter().all(|o| o.distance(pos) > 0.1) {
                own.push(pos);
            }
        }
    }
    if !own.is_empty() {
        return own;
    }
    let mesh = ty.meshes.iter().zip(&ty.mesh_boxes).find(|(m, _)| {
        let name = m.file.file_stem().unwrap_or_default().to_string_lossy();
        let name = name.to_lowercase();
        name.contains("blaulicht") || name.contains("bluelight") || name.contains("gyro")
    });
    if let Some((_, (lo, hi))) = mesh.filter(|(_, (lo, hi))| hi.z > lo.z) {
        // (the lamp is the top of it, over its mount)
        return vec![((*lo + *hi) * 0.5).with_z(hi.z - 0.08)];
    }
    [-0.4, 0.4]
        .map(|side| Vec3::new(x + side, y, roof + 0.05))
        .to_vec()
}

/// How bright lamp `k` is at `time`: a turning mirror's flash, two lamps in turns.
fn flash(time: f32, k: usize) -> f32 {
    let turn = (time * TURNS + 0.5 * k as f32).fract();
    (std::f32::consts::TAU * turn).cos().max(0.0).powi(2)
}

impl Beacons {
    /// After `lights::collect`: the lights of `cars` (exactly those on a call) at `time` (s).
    pub fn push<'a>(
        &mut self,
        coronas: &mut Vec<Corona>,
        lights: &mut Vec<PointLight>,
        cars: impl Iterator<Item = (u64, &'a VehicleInstance)>,
        time: f32,
        night: f32,
    ) {
        let mut before = std::mem::take(&mut self.cars);
        for (id, v) in cars {
            let known = before.iter().position(|c| c.id == id);
            let mut car = known.map_or_else(
                || Car {
                    id,
                    lamps: lamps(&v.ty),
                    own_seen: f32::NEG_INFINITY,
                },
                |k| before.swap_remove(k),
            );
            let body = v.body_rotation();
            let at = |p: Vec3| v.position + body.transform_point3(p).as_dvec3();
            let lamps: Vec<DVec3> = car.lamps.iter().map(|p| at(*p)).collect();
            if own_shines(coronas, &lamps) {
                car.own_seen = time;
            }
            if !(0.0..OWN_DARK).contains(&(time - car.own_seen)) {
                let lit = |k| flash(time, k);
                for (k, position) in lamps.iter().enumerate() {
                    for (size, color) in [(0.9, BLUE), (0.3, CORE)] {
                        coronas.push(Corona {
                            position: *position,
                            size,
                            color,
                            brightness: 1.5 * lit(k),
                            z_offset: 0.3,
                            vehicle_lamp: true,
                            ..Default::default()
                        });
                    }
                }
                if night > DARK {
                    let middle = lamps.iter().sum::<DVec3>() / lamps.len() as f64;
                    lights.push(PointLight {
                        position: middle + DVec3::Z * 0.4,
                        radius: 18.0,
                        color: BLUE,
                        intensity: 0.8 * (0..lamps.len()).map(lit).fold(0.0, f32::max),
                        flash: true,
                        ..Default::default()
                    });
                }
            }
            self.cars.push(car);
        }
    }
}

/// Whether one of the vehicle's own blue lights is lit at one of `lamps`.
fn own_shines(coronas: &[Corona], lamps: &[DVec3]) -> bool {
    coronas.iter().any(|c| {
        c.brightness > 0.05
            && is_blue(c.color)
            && lamps.iter().any(|l| l.distance_squared(c.position) < 0.25)
    })
}

#[cfg(test)]
#[path = "beacons_tests.rs"]
mod tests;
