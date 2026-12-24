//! Which surfaces the lamps light: the others take the shading without the lamps' code
//! (`PIPE_UNLIT`).

use crate::*;

/// How far a vehicle's headlamp shows in the Enhanced picture: past the distance where its light
/// on a white surface is under `UNSEEN` of the screen's white, the daylight drowns it.
pub(crate) fn shown_radius(l: &PointLight, exposure: f32) -> f32 {
    l.radius.min(daylight_reach(l, exposure))
}

/// Tight grid-binning radius for the Enhanced light grid: the distance where this light's
/// windowed falloff drops below `UNSEEN` on a white diffuse surface. Keeps `gpu_light.extra.w`
/// unchanged so the shader's falloff curve inside this radius is bit-exact.
pub(crate) fn effective_bin_radius(l: &PointLight, exposure: f32) -> f32 {
    // 0.002 for directional headlamps (matching `daylight_reach`); 0.004 for point/housed
    // street lamps (< 0.5/255 on asphalt roads, < 1/255 on walls).
    let unseen: f32 = if l.beam != 0.0 { 0.002 } else { 0.004 };
    let r = shown_radius(l, exposure);
    if !(r > 0.0 && exposure > 0.0) {
        return r;
    }
    let colour = l.color.into_iter().fold(0.0f32, f32::max);
    let scale = colour * l.intensity * LAMP_E * exposure / std::f32::consts::PI;
    if scale <= 0.0 {
        return 0.0;
    }
    // Preserve downlight atmospheric halo reach (`lamp_air.wgsl` caps downlights at 7 m).
    let floor_r = if l.housed && l.beam == 0.0 {
        l.radius.min(7.0)
    } else {
        0.0
    };
    let inv_r2 = 1.0 / (l.radius * l.radius);
    let eval = |d: f32| -> f32 {
        let d2 = d * d;
        let q = (d2 * inv_r2).min(1.0);
        let w1 = 1.0 - q * q;
        let window = w1 * w1;
        let e = if l.beam != 0.0 {
            let peak = if l.beam > 0.0 { 2.5 } else { 8.5 };
            peak / d2.max(0.3) * window
        } else {
            let core = if l.core > 0.0 {
                l.core
            } else {
                l.radius * 0.125
            };
            let core2 = core * core;
            core2 / (d2 * d2 + core2 * core2).sqrt() * window
        };
        scale * e
    };
    if eval(r) >= unseen {
        return r;
    }
    if eval(floor_r) < unseen {
        return floor_r;
    }
    let (mut lo, mut hi) = (floor_r, r);
    for _ in 0..7 {
        let mid = 0.5 * (lo + hi);
        if eval(mid) >= unseen {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    hi.min(r)
}

/// Past this reach (m) a headlamp shows on the road: a white wall ten metres ahead gains a tenth
/// of the screen's white.
const DAY_REACH: f32 = 75.0;

fn daylight_reach(l: &PointLight, exposure: f32) -> f32 {
    const UNSEEN: f32 = 0.002;
    // (the most `headlamp_road` gives, lamp_air.wgsl)
    let peak = match l.beam {
        b if b > 0.0 => 2.5,
        b if b < 0.0 => 8.5,
        _ => return f32::INFINITY,
    };
    let colour = l.color.into_iter().fold(0.0, f32::max);
    let shown = colour * l.intensity * LAMP_E * peak * exposure / (std::f32::consts::PI * UNSEEN);
    shown.sqrt()
}

impl Renderer {
    /// The picture's exposure with the eye's adaptation: in a tunnel by day the headlamps show.
    pub(crate) fn shown_exposure(&self) -> Option<f32> {
        let eye = self.tone.exposure_log.as_ref().map_or(0.0, |l| l.ev);
        self.tone.exposure.map(|e| e.exp() * eye.exp2())
    }
}

/// The bit of an instance's draws with the unlit set (`unlit`) where no lamp reaches it.
pub(crate) fn unlit_code(scene: &Scene, inst: &Instance, unlit: bool) -> u8 {
    let (centre, radius) = match unlit {
        true => Renderer::bounding_sphere(scene, inst),
        false => return 0,
    };
    if lamp_reaches(scene, centre, radius, Lit::of(inst)) {
        0
    } else {
        PIPE_UNLIT
    }
}

/// Where a light of the grid that shows in the picture lights anything.
pub(crate) struct LampReach {
    pub(crate) position: Vec3,
    pub(crate) radius: f32,
    /// The way a headlamp's beam goes, level (zero: a lamp that shines every way).
    heading: glam::Vec2,
    /// How steeply a headlamp's light rises at the most.
    slope: f32,
    /// By day: how far it shows on scenery. It is too faint for the ground, which it only grazes.
    day: Option<f32>,
    /// On the side the camera is not: its glints on a wet road go away from the picture.
    behind: bool,
}

impl LampReach {
    pub(crate) fn new(
        l: &PointLight,
        position: Vec3,
        radius: f32,
        camera: Vec3,
        exposure: Option<f32>,
    ) -> Self {
        let level = l.direction.truncate();
        let heading = match l.beam {
            0.0 => glam::Vec2::ZERO,
            _ => level.normalize_or_zero(),
        };
        // (a low beam's cut-off, `headlamp_road` in lamp_air.wgsl: 0.012 over the lamp's tilt)
        let slope = match l.beam {
            b if b > 0.0 => l.direction.z / level.length().max(1e-3) + 0.02,
            _ => f32::INFINITY,
        };
        // (past 0.58 of the reach, half a step of 255 is left on a surface of a usual shade)
        let day = exposure
            .map(|e| daylight_reach(l, e))
            .filter(|reach| *reach < DAY_REACH)
            .map(|reach| radius.min(reach * 0.58));
        Self {
            position,
            radius,
            heading,
            slope,
            day,
            behind: (camera - position).truncate().dot(level) <= 0.0,
        }
    }

    pub(crate) fn lights(&self, centre: Vec3, r: f32, on: Lit) -> bool {
        let d = centre - self.position;
        let reach = match (self.day, on) {
            (Some(near), Lit::Scenery) => near,
            _ => self.radius,
        };
        if d.length_squared() >= (reach + r).powi(2) {
            return false;
        }
        if self.heading == glam::Vec2::ZERO {
            return true;
        }
        let level = d.truncate();
        let ahead = level.dot(self.heading);
        let drowned = match on {
            Lit::Ground => true,
            Lit::Road => self.behind,
            // (towards the camera, a lamp lights the sides turned away from it)
            Lit::Vehicle => !self.behind || ahead < 0.5,
            Lit::Scenery => !self.behind,
        };
        if drowned && self.day.is_some() {
            return false;
        }
        // (`headlamp_road` gives nothing past 45 degrees to either side)
        let aside = level.perp_dot(self.heading).abs() - ahead;
        ahead > -r
            && aside < r * std::f32::consts::SQRT_2
            && (self.slope.is_infinite()
                || d.z - r < self.slope * level.length() + self.slope.abs() * r)
    }
}

/// Conservative 2D half-space culling for directional lights (headlamps and narrow spots)
/// when binning them into the XY light grid.
pub(crate) struct CellCone {
    planes: [(f32, f32, f32); 3],
    count: usize,
}

impl CellCone {
    pub(crate) fn for_light(l: &PointLight, radius: f32, fog_beams: bool) -> Self {
        let mut planes = [(0.0, 0.0, 0.0); 3];
        let mut count = 0;
        if l.beam != 0.0 {
            let fwd = l.direction.truncate().normalize_or_zero();
            if fwd != glam::Vec2::ZERO {
                let s = std::f32::consts::FRAC_1_SQRT_2;
                let left = ((fwd.x - fwd.y) * s, (fwd.x + fwd.y) * s);
                let right = ((fwd.x + fwd.y) * s, (fwd.y - fwd.x) * s);
                // In clear air `lamp_airlight` skips beam lamps, so use the exact 45-deg wedge
                // of `headlamp_road`. In fog, expand to the Thales envelope of closest-ray points.
                let (m_fwd, m_side) = if fog_beams {
                    (-0.15 * radius, -0.51 * radius)
                } else {
                    (0.0, 0.0)
                };
                planes = [
                    (fwd.x, fwd.y, m_fwd),
                    (left.0, left.1, m_side),
                    (right.0, right.1, m_side),
                ];
                count = 3;
            }
        } else if !fog_beams && l.cone[1] > 0.0 && l.direction.length_squared() > 1e-6 {
            let d = l.direction.normalize();
            planes[0] = (d.x, d.y, -radius * d.z.abs());
            count = 1;
        }
        Self { planes, count }
    }

    #[inline]
    pub(crate) fn hits_cell(&self, rx0: f32, rx1: f32, ry0: f32, ry1: f32) -> bool {
        for &(nx, ny, min_dot) in &self.planes[..self.count] {
            let mx = if nx >= 0.0 { rx1 } else { rx0 } * nx;
            let my = if ny >= 0.0 { ry1 } else { ry0 } * ny;
            if mx + my < min_dot {
                return false;
            }
        }
        true
    }
}
/// Whether a light of the grid that shows in the picture reaches the sphere.
pub(crate) fn lamp_reaches(scene: &Scene, centre: Vec3, radius: f32, on: Lit) -> bool {
    scene
        .grid_lights
        .iter()
        .any(|l| l.lights(centre, radius, on))
}

/// What a lamp's light falls on.
#[derive(Clone, Copy)]
pub(crate) enum Lit {
    Ground,
    Road,
    Vehicle,
    Scenery,
}

impl Lit {
    fn of(inst: &Instance) -> Self {
        match inst.render_phase {
            RenderPhase::Terrain => Self::Ground,
            _ if inst.surface || inst.blob => Self::Road,
            RenderPhase::PreSurface
            | RenderPhase::Surface
            | RenderPhase::Spline
            | RenderPhase::OnSurface => Self::Road,
            _ if inst.vehicle_part() => Self::Vehicle,
            _ => Self::Scenery,
        }
    }
}
