//! A body put where somebody else drove the vehicle to.

use super::{AiBody, dir};
use glam::DVec3;

impl AiBody {
    /// Stand at `origin` heading `heading`, beside the way or at an angle to it as the
    /// vehicle was left there, and steer onto the way from there: `place` stands it on the way.
    /// (More than 8 m off the way it is put on it all the same, see `drive`.)
    pub fn stand(
        &mut self,
        origin: DVec3,
        heading: f64,
        speed: f32,
        way: &dyn Fn(f32) -> DVec3,
        ground: Option<&dyn Fn(f64, f64) -> Option<f64>>,
        contact: Option<&dyn crate::rigid::Ground>,
    ) {
        self.place(way, ground, contact, speed);
        self.heading = heading.rem_euclid(360.0);
        self.rear = origin.truncate() + dir(self.heading) * self.rot_long as f64;
        self.ground = None;
        self.contact_z.clear();
        self.step(0.0, speed, way, ground, contact);
    }
}
