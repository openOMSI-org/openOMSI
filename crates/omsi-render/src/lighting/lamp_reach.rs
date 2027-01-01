//! Which surfaces the lamps light: the others take the shading without the lamps' code
//! (`PIPE_UNLIT`).

use crate::*;

/// How far a vehicle's headlamp shows in the Enhanced picture: past the distance where its light
/// on a white surface is under `UNSEEN` of the screen's white, the daylight drowns it.
pub(crate) fn shown_radius(l: &PointLight, exposure: f32) -> f32 {
    l.radius.min(daylight_reach(l, exposure))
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
pub(crate) fn unlit_code(scene: &Scene, inst: &Instance, set: UnlitSet) -> u8 {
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
    let (centre, radius) = Renderer::bounding_sphere(scene, inst);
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

/// Set on a grid entry whose headlamp lights the air over the cell, but no surface in it
/// (the shaders compare with 0x80000000, which an empty slot passes too).
pub(crate) const AIR_ONLY: u32 = 1 << 31;

pub(crate) fn beam_heading(l: &PointLight) -> Option<glam::Vec2> {
    l.direction
        .truncate()
        .try_normalize()
        .filter(|_| l.beam != 0.0)
}

/// `headlamp_road` gives nothing past 45 degrees to either side.
pub(crate) fn beam_misses_cell(heading: glam::Vec2, to_cell: glam::Vec2) -> bool {
    [heading, heading + heading.perp(), heading - heading.perp()]
        .iter()
        .any(|n| n.dot(to_cell) + (n.x.abs() + n.y.abs()) * LIGHT_CELL * 0.5 < -0.1)
}

#[test]
fn a_cell_the_beam_misses_has_no_point_within_45_degrees_of_it() {
    let (mut missed, mut lit) = (0, 0);
    for turn in 0..48 {
        let heading = glam::Vec2::from_angle(turn as f32 * std::f32::consts::TAU / 48.0);
        for k in 0..81 {
            let to_cell = glam::Vec2::new((k % 9) as f32 - 4.3, (k / 9) as f32 - 4.1) * LIGHT_CELL;
            let in_beam = (0..441).any(|p| {
                let share = glam::Vec2::new((p % 21) as f32, (p / 21) as f32) / 20.0 - 0.5;
                let at = to_cell + share * LIGHT_CELL;
                at.dot(heading) > at.perp_dot(heading).abs()
            });
            let misses = beam_misses_cell(heading, to_cell);
            assert!(!(misses && in_beam), "{heading} {to_cell}");
            missed += i32::from(misses);
            lit += i32::from(in_beam);
        }
    }
    assert!(missed > 48 * 81 / 2 && lit > 48 * 81 / 5, "{missed} {lit}");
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
