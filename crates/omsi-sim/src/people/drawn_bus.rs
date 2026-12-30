//! A bus as the picture shows it, for what is drawn in and on it.

use super::*;

#[derive(Debug, Clone)]
pub struct DrawnBus {
    pub pos: DVec3,
    pub rot: Mat4,
    pub heading: f64,
    pub trailers: Vec<PartFrame>,
}

impl DrawnBus {
    pub fn of(v: &VehicleInstance, cabin: &Cabin) -> DrawnBus {
        DrawnBus {
            pos: v.position,
            rot: v.body_rotation(),
            heading: v.heading,
            trailers: part_frames(v, cabin),
        }
    }

    pub fn world(&self, local: Vec3) -> DVec3 {
        train_point(self.pos, &self.rot, &self.trailers, local)
    }

    pub fn heading_at(&self, local: Vec3) -> f64 {
        train_heading(self.heading, &self.trailers, local)
    }

    pub fn tilt_at(&self, local: Vec3) -> Mat4 {
        train_tilt(&self.rot, self.heading, &self.trailers, local)
    }
}
