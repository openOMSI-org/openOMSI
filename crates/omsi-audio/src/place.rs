//! Places for the mixer, told from a point near the listener: on a map in world coordinates,
//! thousands of kilometres from 0, an `f32` is half a metre coarse and a sound in the cab jumps.

use glam::{DVec3, Vec3};
use parking_lot::RwLock;

static ORIGIN: RwLock<DVec3> = RwLock::new(DVec3::ZERO);

/// From here (m) an `f32` is still 2 mm fine.
const FAR: f64 = 20_000.0;

pub fn origin() -> DVec3 {
    *ORIGIN.read()
}

/// The listener is at `ear` (world): far from the origin, that moves there.
pub fn hear_from(ear: DVec3) {
    if ear.is_finite() && (ear - origin()).length() > FAR {
        *ORIGIN.write() = ear.round();
    }
}

/// `at` (world) as the mixer wants it.
pub fn near(at: DVec3) -> Vec3 {
    (at - origin()).as_vec3()
}

/// The world place of one of the mixer's.
pub fn world(at: Vec3) -> DVec3 {
    origin() + at.as_dvec3()
}
