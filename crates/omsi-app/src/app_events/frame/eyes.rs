//! The eyes between the last two ticks, as the bus is: the driver's head in it and the camera
//! of the player on foot. Moved on the ticks alone, the view shook against a bus or a street
//! drawn at the screen's rate.

use super::*;
use glam::Vec3;
use omsi_render::Camera;

/// What a walker covers in a tick is centimetres: further, the camera was put somewhere.
const JUMP_M: f64 = 2.0;

#[derive(Default)]
pub(crate) struct EyeBlend {
    /// The driver's head before the last tick, and whose it is.
    head: Option<(u64, Vec3, Vec3)>,
    /// The walker's camera before the last tick.
    before: Option<Camera>,
    /// The walker's camera as the simulation has it, and as this frame drew it.
    shown: Option<(Camera, Camera)>,
}

/// The driver's head as the simulation has it and as it was drawn.
pub(crate) struct Head {
    sim: (Vec3, Vec3),
    drawn: (Vec3, Vec3),
}

impl Head {
    pub(super) fn back(self, p: &mut Player) {
        if (p.head, p.head_idle.offset) == self.drawn {
            (p.head, p.head_idle.offset) = self.sim;
        }
    }
}

impl EyeBlend {
    pub(super) fn head_to_drawn(&self, p: &mut Player, alpha: f32) -> Head {
        let sim = (p.head, p.head_idle.offset);
        if let Some((_, head, idle)) = self.head.filter(|h| h.0 == p.uid) {
            p.head = head.lerp(p.head, alpha);
            p.head_idle.offset = idle.lerp(p.head_idle.offset, alpha);
        }
        Head {
            sim,
            drawn: (p.head, p.head_idle.offset),
        }
    }
}

fn turn_between(a: f32, b: f32, alpha: f32) -> f32 {
    a + ((b - a + 540.0).rem_euclid(360.0) - 180.0) * alpha
}

fn camera_between(a: &Camera, b: &Camera, alpha: f32) -> Camera {
    if (b.position - a.position).length() > JUMP_M {
        return *b;
    }
    Camera {
        position: a.position.lerp(b.position, alpha as f64),
        yaw: turn_between(a.yaw, b.yaw, alpha),
        pitch: a.pitch + (b.pitch - a.pitch) * alpha,
        roll: a.roll + (b.roll - a.roll) * alpha,
        ..*b
    }
}

fn stands_at(a: &Camera, b: &Camera) -> bool {
    a.position == b.position && a.yaw == b.yaw && a.pitch == b.pitch && a.roll == b.roll
}

impl App {
    fn walks(&self) -> bool {
        self.view == "foot" && self.session.on_foot.is_some()
    }

    /// Before the frame's last tick.
    pub(super) fn remember_eyes(&mut self) {
        self.cam.eyes.head = self
            .player
            .as_ref()
            .map(|p| (p.uid, p.head, p.head_idle.offset));
        self.cam.eyes.before = self.camera.filter(|_| self.walks());
    }

    /// The walker's camera where the frame draws it. `aboard`: its place is already the drawn
    /// bus's, only the look is left.
    pub(super) fn walker_to_drawn(&mut self, aboard: bool) {
        if self.paused || !self.walks() {
            return;
        }
        let alpha = self.fixed_tick.alpha();
        let (Some(cam), Some(before)) = (self.camera.as_mut(), self.cam.eyes.before) else {
            return;
        };
        let sim = *cam;
        *cam = camera_between(&before, &sim, alpha);
        if aboard {
            cam.position = sim.position;
        }
        self.cam.eyes.shown = Some((sim, *cam));
    }

    /// The walker's camera back where the simulation has it, unless something else took it.
    pub(super) fn eyes_back_to_sim(&mut self) {
        let (Some((sim, drawn)), Some(cam)) = (self.cam.eyes.shown.take(), self.camera.as_mut())
        else {
            return;
        };
        if stands_at(cam, &drawn) {
            *cam = Camera {
                fov_deg: cam.fov_deg,
                ..sim
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cam(x: f64, yaw: f32) -> Camera {
        Camera {
            position: glam::DVec3::new(x, 0.0, 1.6),
            yaw,
            pitch: 0.0,
            roll: 0.0,
            fov_deg: 60.0,
            near: 0.1,
            far: 6000.0,
        }
    }

    #[test]
    fn a_steady_walk_and_turn_are_steady_at_the_screen_s_rate() {
        // 144 pictures a second of a walk and turn stepped at 60: every picture moves as far
        // as the next, the turn going through north
        let mut step = omsi_sim::tick::FixedStep::new(60.0);
        let at = |n: u64| cam(n as f64 * 0.03, (355.0 + n as f32 * 1.5).rem_euclid(360.0));
        let mut seen = Vec::new();
        for _ in 0..144 {
            let t = step.advance(1.0 / 144.0);
            if step.ticks() >= 2 {
                let n = step.ticks();
                seen.push(camera_between(&at(n - 1), &at(n), t.alpha));
            }
        }
        for w in seen.windows(2) {
            let dx = w[1].position.x - w[0].position.x;
            let dyaw = turn_between(0.0, w[1].yaw - w[0].yaw, 1.0);
            assert!((dx - 0.03 * 60.0 / 144.0).abs() < 1e-3, "{dx}");
            assert!((dyaw - 1.5 * 60.0 / 144.0).abs() < 2e-2, "{dyaw}");
        }
    }

    #[test]
    fn a_camera_put_elsewhere_is_not_swept_there() {
        let far = cam(50.0, 90.0);
        assert!(stands_at(&camera_between(&cam(0.0, 0.0), &far, 0.4), &far));
    }
}
