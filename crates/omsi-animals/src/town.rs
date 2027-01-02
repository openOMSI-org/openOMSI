use crate::Surroundings;
use glam::{DVec2, DVec3};

/// A level town: a street along x, and houses 12 m high on a grid beside it.
pub struct Town;

impl Surroundings for Town {
    fn floor(&self, _: DVec2, _: f64) -> Option<f64> {
        Some(30.0)
    }

    fn covered(&self, p: DVec3) -> bool {
        let y = p.y.abs();
        p.z < 42.0 && (14.0..24.0).contains(&y) && p.x.rem_euclid(30.0) < 22.0
    }

    fn off_road(&self, p: DVec3) -> bool {
        p.y.abs() > 4.0
    }

    fn pavement(&self, p: DVec3) -> bool {
        p.y.abs() > 4.0
    }
}

pub const DT: f32 = 1.0 / 60.0;

pub fn eye() -> DVec3 {
    DVec3::new(0.0, 0.0, 32.0)
}
