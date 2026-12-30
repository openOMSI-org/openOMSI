//! The wheels of what somebody pushes, pulls or sits in: which nodes of a model they are
//! (`model.rs` cuts them out of it), and how far each has turned with the way it went. In a
//! bend the outer wheel goes further; on the spot one goes forward and the other back.

use glam::{Mat4, Vec3};
use omsi_o3d::{Mesh, Triangle};

/// The node of a model that is the whole of it but for its wheels, made of fewer triangles.
const FAR: &str = "far";
/// The nodes of a model that turn on their axle, by how their names begin.
const NODES: [&str; 2] = ["wheel_", "handrim_"];
/// A wheel smaller than this is left as it stands (m).
const SMALLEST: f32 = 0.03;

/// How far somebody's wheels have gone.
#[derive(Default, Clone, Copy)]
pub struct Rolled {
    /// The way of the middle over the floor (m), and the turns made (radians, clockwise).
    way: f32,
    turned: f32,
    faced: Option<f64>,
}

impl Rolled {
    /// `dt` seconds on: rolling at `speed` (m/s), facing `heading` (degrees, clockwise).
    pub fn roll(&mut self, speed: f32, heading: f64, dt: f32) {
        let dt = dt.clamp(1e-3, 0.25);
        self.way += speed * dt;
        if let Some(was) = self.faced.replace(heading) {
            let turned = (heading - was + 540.0).rem_euclid(360.0) - 180.0;
            // (somebody put elsewhere has not turned there)
            self.turned += (turned as f32).to_radians().clamp(-2.5 * dt, 2.5 * dt);
        }
    }

    /// Where the wheel on `axle` (in its piece's frame, standing on the floor) is now.
    pub fn wheel(&self, axle: Vec3) -> Mat4 {
        let way = self.way - self.turned * axle.x;
        Mat4::from_translation(axle) * Mat4::from_rotation_x(-way / axle.z)
    }
}

/// A model file's parts.
pub(super) struct Parts {
    pub body: Mesh,
    /// What turns on each axle (a wheel with its push rim), about the axle: where that is in
    /// the model's frame.
    pub wheels: Vec<(Vec3, Mesh)>,
    /// The body as drawn from afar (none: the same).
    pub far: Option<Mesh>,
}

pub(super) fn cut(model: Mesh) -> Parts {
    let mut axles: Vec<(Vec3, Vec<std::ops::Range<u32>>)> = Vec::new();
    for part in &model.parts {
        // (the wheel stands on the floor: its radius is its axle's height)
        let turns = NODES.iter().any(|n| part.name.starts_with(n));
        if !turns || part.origin.y < SMALLEST {
            continue;
        }
        match axles.iter_mut().find(|a| a.0.distance(part.origin) < 1e-3) {
            Some(a) => a.1.push(part.vertices.clone()),
            None => axles.push((part.origin, vec![part.vertices.clone()])),
        }
    }
    let light = model.parts.iter().find(|p| p.name == FAR);
    let light = light.map(|p| p.vertices.clone());
    let on = |v: u32| axles.iter().any(|a| a.1.iter().any(|r| r.contains(&v)));
    let is_far = |v: u32| light.as_ref().is_some_and(|r| r.contains(&v));
    let body = only(&model, &|v| !on(v) && !is_far(v), Vec3::ZERO);
    if (axles.is_empty() && light.is_none()) || body.triangles.is_empty() {
        return Parts {
            body: model,
            wheels: Vec::new(),
            far: None,
        };
    }
    let far = light.is_some().then(|| only(&model, &is_far, Vec3::ZERO));
    let wheels = axles
        .iter()
        .map(|(axle, of)| {
            let wheel = only(&model, &|v| of.iter().any(|r| r.contains(&v)), *axle);
            // (a model file has y up, the game z)
            (Vec3::new(axle.x, axle.z, axle.y), wheel)
        })
        .collect();
    Parts { body, wheels, far }
}

/// The triangles of `model` at the vertices `keep` says, seen from `from`.
fn only(model: &Mesh, keep: &dyn Fn(u32) -> bool, from: Vec3) -> Mesh {
    let mut at = vec![u32::MAX; model.vertices.len()];
    let mut out = Mesh {
        materials: model.materials.clone(),
        transform: model.transform,
        ..Default::default()
    };
    for t in model.triangles.iter().filter(|t| keep(t.indices[0])) {
        let indices = t.indices.map(|i| {
            let at = &mut at[i as usize];
            if *at == u32::MAX {
                *at = out.vertices.len() as u32;
                let mut v = model.vertices[i as usize];
                v.position -= from;
                out.vertices.push(v);
            }
            *at
        });
        out.triangles.push(Triangle {
            indices,
            material: t.material,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A point of the tread that touches the floor stays where it is while the wheel rolls on
    /// (it does not slip), and the front of a wheel goes down.
    #[test]
    fn a_wheel_rolls_without_slipping() {
        let axle = Vec3::new(0.3, -0.12, 0.3);
        let mut r = Rolled::default();
        r.roll(1.0, 90.0, 0.01);
        let start = r;
        let tread = |r: &Rolled, p| r.wheel(axle).transform_point3(p);
        let touches = start
            .wheel(axle)
            .inverse()
            .transform_point3(Vec3::new(0.3, -0.12, 0.0));
        let front = start
            .wheel(axle)
            .inverse()
            .transform_point3(Vec3::new(0.3, 0.18, 0.3));
        r.roll(1.0, 90.0, 0.01);
        let moved = tread(&r, touches) - Vec3::new(0.3, -0.12, 0.0);
        assert!((moved.y + 0.01).abs() < 1e-3, "{moved}");
        assert!(tread(&r, front).z < 0.295);
    }

    /// Turning clockwise on the spot, the left wheel goes forward and the right one back.
    #[test]
    fn turning_on_the_spot_turns_the_wheels_apart() {
        let mut r = Rolled::default();
        for k in 0..10 {
            r.roll(0.0, k as f64 * 2.0 + 355.0, 0.1);
        }
        let front = |x: f32| {
            let w = r.wheel(Vec3::new(x, 0.0, 0.3));
            w.transform_point3(Vec3::new(0.0, 0.3, 0.0)).z - 0.3
        };
        assert!(front(-0.3) < -0.01 && front(0.3) > 0.01);
        assert!((front(-0.3) + front(0.3)).abs() < 1e-4);
    }
}
