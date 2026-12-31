//! Which casters can throw the sun's shadow into the picture.

use crate::*;

/// How much wider than the picture a kept map is drawn, and how far (m) the camera may move
/// before it is drawn again.
const KEPT_WIDEN: f32 = 1.25;
const KEPT_MOVE: f32 = 1.0;

/// What the camera sees: its place and the four edges of its picture, unit vectors.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Seen {
    eye: Vec3,
    forward: Vec3,
    edges: [Vec3; 4],
}

impl Seen {
    pub(crate) fn new(camera: &Camera, eye: Vec3, aspect: f32) -> Self {
        Self::wide(camera, eye, aspect, 1.0)
    }

    /// The same for a map that later frames look up as well.
    pub(crate) fn kept(camera: &Camera, eye: Vec3, aspect: f32) -> Self {
        Self::wide(camera, eye, aspect, KEPT_WIDEN)
    }

    fn wide(camera: &Camera, eye: Vec3, aspect: f32, widen: f32) -> Self {
        let forward = camera.forward().normalize();
        let right = forward.cross(camera.up()).normalize();
        let high = (camera.fov_deg.to_radians() * 0.5).tan() * widen;
        let (up, right) = (right.cross(forward) * high, right * high * aspect);
        Self {
            eye,
            forward,
            edges: [up + right, up - right, -up - right, right - up]
                .map(|e| (forward + e).normalize()),
        }
    }
}

/// The picture's pyramid swept towards the sun: a caster outside it shades nothing seen.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SunSweep {
    eye: Vec3,
    /// Inwards, with the least distance along it.
    planes: [(Vec3, f32); 11],
    count: usize,
    from: f32,
    pad: f32,
}

impl SunSweep {
    /// `from`: nothing nearer to the eye looks the map up. `pad`: the lookup's reach (m).
    pub(crate) fn new(seen: &Seen, sun: Vec3, from: f32, pad: f32) -> Self {
        let mut s = Self {
            eye: seen.eye,
            planes: [(Vec3::ZERO, 0.0); 11],
            count: 0,
            from,
            pad,
        };
        let [a, b, c, d] = seen.edges;
        let rays = [a, b, c, d, sun];
        for i in 0..5 {
            for j in i + 1..5 {
                let n = rays[i].cross(rays[j]);
                if n.length() < 1e-3 {
                    continue;
                }
                let n = n.normalize();
                for n in [n, -n] {
                    if rays.iter().all(|r| n.dot(*r) > -1e-5) {
                        s.push(n, 0.0);
                    }
                }
            }
        }
        let ahead = (seen.forward - sun * seen.forward.dot(sun).min(0.0)).normalize_or_zero();
        let least = seen
            .edges
            .iter()
            .fold(f32::MAX, |m, e| m.min(ahead.dot(*e)));
        if from > 0.0 && least > 0.0 && least <= 1.0 {
            s.push(ahead, from * least);
        }
        s
    }

    fn push(&mut self, n: Vec3, least: f32) {
        if self.count < self.planes.len() {
            self.planes[self.count] = (n, least);
            self.count += 1;
        }
    }

    pub(crate) fn touches(&self, centre: Vec3, radius: f32) -> bool {
        let at = centre - self.eye;
        self.planes[..self.count]
            .iter()
            .all(|(n, least)| n.dot(at) >= least - radius - self.pad - KEPT_MOVE)
    }

    /// Whether a map drawn for this sweep still has all that `seen` can look up.
    pub(crate) fn holds(&self, seen: &Seen) -> bool {
        let moved = seen.eye - self.eye;
        self.planes[..self.count].iter().all(|(n, least)| {
            n.dot(moved) >= -KEPT_MOVE
                && seen
                    .edges
                    .iter()
                    .all(|e| n.dot(*e) * self.from.max(1.0) >= least - 1e-3)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera(yaw: f32, pitch: f32) -> Camera {
        Camera {
            position: DVec3::ZERO,
            yaw,
            pitch,
            roll: 0.0,
            fov_deg: 60.0,
            near: 0.1,
            far: 3000.0,
        }
    }

    /// Whatever shades a point of the picture is kept, from every side and under every sun.
    #[test]
    fn a_caster_that_shades_the_picture_is_never_left_out() {
        let mut seed = 7u32;
        let mut random = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1 << 24) as f32
        };
        let (mut left_out, mut all) = (0, 0);
        for _ in 0..400 {
            let c = camera(random() * 360.0, random() * 80.0 - 40.0);
            let eye = Vec3::new(random() * 500.0, random() * 500.0, 3.0);
            let (turn, height) = (random() * std::f32::consts::TAU, 0.03 + random() * 1.4);
            let sun = Vec3::new(
                turn.cos() * height.cos(),
                turn.sin() * height.cos(),
                height.sin(),
            );
            let now = Seen::new(&c, eye, 16.0 / 9.0);
            let from = if random() < 0.5 { 0.0 } else { 19.0 };
            let sweep = SunSweep::new(&Seen::kept(&c, eye, 16.0 / 9.0), sun, from, 0.0);
            assert!(sweep.holds(&now));
            for _ in 0..50 {
                let w = [random(), random(), random(), random()];
                let ray = (0..4).fold(Vec3::ZERO, |r, i| r + now.edges[i] * w[i]);
                let seen = eye + ray.normalize() * (from + random() * 150.0);
                assert!(sweep.touches(seen + sun * random() * 200.0, 0.0));
                let near = Vec3::new(random() - 0.5, random() - 0.5, random() * 0.1) * 280.0;
                all += 1;
                left_out += u32::from(!sweep.touches(eye + near, 2.0));
            }
        }
        assert!(left_out * 3 > all, "{left_out} of {all}");
    }

    #[test]
    fn a_kept_map_is_drawn_again_once_the_camera_has_turned_or_moved_away() {
        let sun = Vec3::new(0.3, 0.2, 0.9).normalize();
        let look = |yaw, x| Seen::new(&camera(yaw, 0.0), Vec3::new(x, 0.0, 2.0), 1.6);
        let kept = Seen::kept(&camera(0.0, 0.0), Vec3::new(0.0, 0.0, 2.0), 1.6);
        let sweep = SunSweep::new(&kept, sun, 19.0, 0.5);
        assert!(sweep.holds(&look(0.0, 0.0)) && sweep.holds(&look(2.0, 0.5)));
        assert!(!sweep.holds(&look(30.0, 0.0)) && !sweep.holds(&look(0.0, 40.0)));
    }
}
