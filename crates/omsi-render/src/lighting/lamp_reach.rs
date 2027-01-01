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
    // 0.002 linear for directional headlamps (matching `daylight_reach`); 0.0006 linear for
    // point/housed street lamps (~2/255 sRGB on a white wall, < 1/255 on typical walls/asphalt).
    let unseen: f32 = if l.beam != 0.0 { 0.002 } else { 0.0006 };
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

/// Which draws of a frame take the unlit set (`PassPipelines::unlit`).
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum UnlitSet {
    None,
    /// Enhanced's: all that no lamp reaches.
    Lamps,
    /// The `SIMPLE` shading's; `grain`: the ground and the roads have their detail and keep it.
    Simple {
        grain: bool,
    },
}

impl UnlitSet {
    pub(crate) fn of(set: &PassPipelines, f: &passes::FrameCtx) -> Self {
        match f.enhanced {
            _ if set.unlit.is_empty() => Self::None,
            true => Self::Lamps,
            false if f.simple => Self::Simple {
                grain: f.lighting.detail,
            },
            false => Self::None,
        }
    }
}

/// The bit of an instance's draws with the unlit set where no lamp reaches it.
pub(crate) fn unlit_code(scene: &Scene, inst_idx: usize, inst: &Instance, set: UnlitSet) -> u8 {
    let kept = match set {
        UnlitSet::None => true,
        UnlitSet::Lamps => false,
        UnlitSet::Simple { grain } => (grain && has_grain(inst)) || saloon_lit(scene, inst),
    };
    if kept {
        return 0;
    }
    if scene.grid_lights.is_empty() {
        return PIPE_UNLIT;
    }
    let (centre, radius) = if scene.cache_bounds && inst_idx < scene.view_spheres.len() {
        scene.view_spheres[inst_idx]
    } else {
        Renderer::bounding_sphere(scene, inst)
    };
    if lamp_reaches(scene, centre, radius, Lit::of(inst)) {
        0
    } else {
        PIPE_UNLIT
    }
}

/// The bit of a draw with the unlit set: `unlit` is its instance's (`unlit_code`), and outside
/// Enhanced the material must be simple as well.
pub(crate) fn unlit_draw(unlit: u8, set: UnlitSet, pipe: u8, mat: &Material) -> u8 {
    if set == UnlitSet::Lamps || (mat.simple && simple_slot(pipe)) {
        unlit
    } else {
        0
    }
}

/// Whether the instance takes the ground's detail (09_vanilla.wgsl `detail_noise`).
fn has_grain(inst: &Instance) -> bool {
    inst.render_phase == RenderPhase::Terrain
        || inst.blob
        || inst.ground_layer
        || inst.decal
        || inst.surface
}

/// Whether the vehicle's saloon lamps light the instance (06_lights.wgsl `interior_lamps`).
fn saloon_lit(scene: &Scene, inst: &Instance) -> bool {
    if inst.interior_lamps == 0 {
        return inst.interior > 0.0;
    }
    let first = (inst.interior_lamps / LAMP_CODE_STRIDE) as usize;
    let count = (inst.interior_lamps % LAMP_CODE_STRIDE) as usize;
    let mut lamps = scene.interior_lights.iter().skip(first).take(count);
    lamps.any(|l| l.intensity > 0.0)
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

    /// Outside Enhanced a lamp shines every way, whatever its beam.
    pub(crate) fn round(position: Vec3, radius: f32) -> Self {
        Self {
            position,
            radius,
            heading: glam::Vec2::ZERO,
            slope: f32::INFINITY,
            day: None,
            behind: false,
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

/// Coarse 2D spatial index over `Scene::grid_lights` (clamped monotonic cell bounds).
///
/// Any overlapping light and instance XY intervals share at least one clamped cell, so
/// querying only the instance's clamped cell range is exact while avoiding O(V * L) scans.
const REACH_SIDE: usize = 32;
const REACH_CELLS: usize = REACH_SIDE * REACH_SIDE;

#[derive(Default)]
pub(crate) struct GridLightIndex {
    offsets: Vec<u32>,
    entries: Vec<u32>,
    origin: [f32; 2],
    inv_step: f32,
    min: [f32; 2],
    max: [f32; 2],
    count: usize,
}

impl GridLightIndex {
    #[inline]
    fn cell_coord(v: f32, origin: f32, inv_step: f32) -> usize {
        let c = ((v - origin) * inv_step).floor();
        if c <= 0.0 {
            0
        } else if c >= (REACH_SIDE - 1) as f32 {
            REACH_SIDE - 1
        } else {
            c as usize
        }
    }

    pub(crate) fn rebuild(&mut self, lights: &[LampReach], origin: [f32; 2], span: f32) {
        self.count = lights.len();
        self.origin = origin;
        self.inv_step = if span > 0.0 {
            REACH_SIDE as f32 / span
        } else {
            0.0
        };
        if lights.is_empty() || self.inv_step <= 0.0 {
            self.entries.clear();
            self.min = [f32::INFINITY; 2];
            self.max = [f32::NEG_INFINITY; 2];
            return;
        }
        let mut counts = [0u32; REACH_CELLS];
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for l in lights {
            let x0 = l.position.x - l.radius;
            let x1 = l.position.x + l.radius;
            let y0 = l.position.y - l.radius;
            let y1 = l.position.y + l.radius;
            min_x = min_x.min(x0);
            min_y = min_y.min(y0);
            max_x = max_x.max(x1);
            max_y = max_y.max(y1);
            let ix0 = Self::cell_coord(x0, origin[0], self.inv_step);
            let ix1 = Self::cell_coord(x1, origin[0], self.inv_step);
            let iy0 = Self::cell_coord(y0, origin[1], self.inv_step);
            let iy1 = Self::cell_coord(y1, origin[1], self.inv_step);
            for y in iy0..=iy1 {
                let row = y * REACH_SIDE;
                for x in ix0..=ix1 {
                    counts[row + x] += 1;
                }
            }
        }
        self.min = [min_x, min_y];
        self.max = [max_x, max_y];
        self.offsets.resize(REACH_CELLS + 1, 0);
        let mut total = 0u32;
        for (cell, &c) in counts.iter().enumerate() {
            self.offsets[cell] = total;
            total += c;
        }
        self.offsets[REACH_CELLS] = total;
        self.entries.resize(total as usize, 0);
        let mut cursors = [0u32; REACH_CELLS];
        cursors.copy_from_slice(&self.offsets[..REACH_CELLS]);
        for (idx, l) in lights.iter().enumerate() {
            let ix0 = Self::cell_coord(l.position.x - l.radius, origin[0], self.inv_step);
            let ix1 = Self::cell_coord(l.position.x + l.radius, origin[0], self.inv_step);
            let iy0 = Self::cell_coord(l.position.y - l.radius, origin[1], self.inv_step);
            let iy1 = Self::cell_coord(l.position.y + l.radius, origin[1], self.inv_step);
            for y in iy0..=iy1 {
                let row = y * REACH_SIDE;
                for x in ix0..=ix1 {
                    let pos = cursors[row + x] as usize;
                    self.entries[pos] = idx as u32;
                    cursors[row + x] = (pos + 1) as u32;
                }
            }
        }
    }

    pub(crate) fn reaches(&self, lights: &[LampReach], centre: Vec3, radius: f32, on: Lit) -> bool {
        if lights.is_empty() {
            return false;
        }
        if self.count != lights.len()
            || self.offsets.len() != REACH_CELLS + 1
            || !centre.is_finite()
            || !radius.is_finite()
        {
            return lights.iter().any(|l| l.lights(centre, radius, on));
        }
        if centre.x + radius < self.min[0]
            || centre.x - radius > self.max[0]
            || centre.y + radius < self.min[1]
            || centre.y - radius > self.max[1]
        {
            return false;
        }
        let ix0 = Self::cell_coord(centre.x - radius, self.origin[0], self.inv_step);
        let ix1 = Self::cell_coord(centre.x + radius, self.origin[0], self.inv_step);
        let iy0 = Self::cell_coord(centre.y - radius, self.origin[1], self.inv_step);
        let iy1 = Self::cell_coord(centre.y + radius, self.origin[1], self.inv_step);
        if (ix1 - ix0 + 1) * (iy1 - iy0 + 1) > 16 {
            return lights.iter().any(|l| l.lights(centre, radius, on));
        }
        for y in iy0..=iy1 {
            let row = y * REACH_SIDE;
            for x in ix0..=ix1 {
                let cell = row + x;
                let a = self.offsets[cell] as usize;
                let b = self.offsets[cell + 1] as usize;
                for &idx in &self.entries[a..b] {
                    if lights[idx as usize].lights(centre, radius, on) {
                        return true;
                    }
                }
            }
        }
        false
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
        .grid_light_index
        .reaches(&scene.grid_lights, centre, radius, on)
}

#[cfg(test)]
mod grid_index_tests {
    use super::*;

    #[test]
    fn grid_light_index_matches_linear_scan() {
        let mut lights = Vec::new();
        for i in 0..40 {
            let x = (i as f32 - 20.0) * 18.0;
            let y = ((i * 7) % 35) as f32 * 15.0 - 220.0;
            let l = PointLight {
                position: DVec3::new(x as f64, y as f64, 4.0),
                color: [1.0, 0.9, 0.8],
                intensity: 3.0,
                radius: 12.0 + (i % 5) as f32 * 6.0,
                direction: if i % 3 == 0 {
                    Vec3::new(1.0, 0.2, -0.1)
                } else {
                    Vec3::ZERO
                },
                beam: if i % 3 == 0 { 1.0 } else { 0.0 },
                ..Default::default()
            };
            lights.push(LampReach::new(
                &l,
                Vec3::new(x, y, 4.0),
                l.radius,
                Vec3::ZERO,
                None,
            ));
        }
        let mut index = GridLightIndex::default();
        index.rebuild(&lights, [-256.0, -256.0], 512.0);
        for sx in (-320..=320).step_by(23) {
            for sy in (-320..=320).step_by(29) {
                for r in [0.5f32, 4.0, 35.0, 180.0] {
                    let c = Vec3::new(sx as f32, sy as f32, 2.0);
                    for on in [Lit::Ground, Lit::Road, Lit::Vehicle, Lit::Scenery] {
                        let expected = lights.iter().any(|l| l.lights(c, r, on));
                        let actual = index.reaches(&lights, c, r, on);
                        assert_eq!(actual, expected, "mismatch at ({sx}, {sy}) r={r}");
                    }
                }
            }
        }
    }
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
