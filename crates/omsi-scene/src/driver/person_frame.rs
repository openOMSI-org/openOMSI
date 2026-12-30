//! The driver's points between the model's frame and the person's.

use super::*;

impl DriverFigure {
    /// A model-frame point in the person's frame (feet at the slid floor point, facing the
    /// seat's heading), and back.
    pub(super) fn to_person(&self, q: Vec3) -> Vec3 {
        let h = self.heading.to_radians();
        self.turn_to_person(q - (self.floor + Vec3::new(h.sin(), h.cos(), 0.0) * self.slide))
    }

    /// A direction of the model's frame in the person's.
    pub(super) fn turn_to_person(&self, d: Vec3) -> Vec3 {
        let h = self.heading.to_radians();
        Vec3::new(
            d.x * h.cos() - d.y * h.sin(),
            d.x * h.sin() + d.y * h.cos(),
            d.z,
        )
    }

    pub(super) fn from_person(&self, d: Vec3) -> Vec3 {
        let h = self.heading.to_radians();
        let floor = self.floor + Vec3::new(h.sin(), h.cos(), 0.0) * self.slide;
        floor
            + Vec3::new(
                d.x * h.cos() + d.y * h.sin(),
                -d.x * h.sin() + d.y * h.cos(),
                d.z,
            )
    }

    /// Keep the posed elbows (person frame) for the next hands' frames; how far they moved.
    pub(super) fn keep_elbows(&mut self, posed: &[Vec3; 2]) -> f32 {
        let now = posed.map(|e| self.from_person(e));
        let moved = self
            .elbows
            .map(|e| (0..2).map(|k| (e[k] - now[k]).length()).fold(0.0, f32::max))
            .unwrap_or(1.0);
        self.elbows = Some(now);
        moved
    }
}
