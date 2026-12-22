//! Which surfaces the lamps light: the others take the shading without the lamps' code
//! (`PIPE_UNLIT`).

use crate::*;

/// How far a vehicle's headlamp shows in the Enhanced picture: past the distance where its light
/// on a white surface is under `UNSEEN` of the screen's white, the daylight drowns it.
pub(crate) fn shown_radius(l: &PointLight, exposure: f32) -> f32 {
    const UNSEEN: f32 = 0.002;
    // (the most `headlamp_road` gives, lamp_air.wgsl)
    let peak = match l.beam {
        b if b > 0.0 => 2.5,
        b if b < 0.0 => 8.5,
        _ => return l.radius,
    };
    let colour = l.color.into_iter().fold(0.0, f32::max);
    let shown = colour * l.intensity * LAMP_E * peak * exposure / (std::f32::consts::PI * UNSEEN);
    l.radius.min(shown.sqrt())
}

/// The bit of an instance's draws with the unlit set (`unlit`) where no lamp reaches it.
pub(crate) fn unlit_code(scene: &Scene, inst: &Instance, unlit: bool) -> u8 {
    let (centre, radius) = match unlit {
        true => Renderer::bounding_sphere(scene, inst),
        false => return 0,
    };
    if lamp_reaches(scene, centre, radius) {
        0
    } else {
        PIPE_UNLIT
    }
}

/// Whether a light of the grid that shows in the picture reaches the sphere.
pub(crate) fn lamp_reaches(scene: &Scene, centre: Vec3, radius: f32) -> bool {
    scene.grid_lights.iter().any(|&(p, reach, heading)| {
        let d = centre - p;
        d.length_squared() < (reach + radius).powi(2)
            && (heading == glam::Vec2::ZERO || d.truncate().dot(heading) > -radius)
    })
}
