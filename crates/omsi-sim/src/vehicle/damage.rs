//! Collision damage of a vehicle: the hits on moving vehicles handed to the traffic, the
//! hits an AI car takes (its collision event), and openOMSI's realistic damage: dents that
//! crumple the body round a blow, scratches where it slid along something, glass that
//! breaks as its kind breaks, and an engine that runs worse and smokes once it is hit.
//!
//! The realistic damage is on by default (the `realistic_damage` setting,
//! [`set_realistic_damage`]); off, a vehicle takes none, as in OMSI 2. The collision
//! scripts' `coll_energy` and `{trigger:collision}` are the same either way. A modder tunes
//! it per vehicle with the `.bus` file's `[damage_*]` keywords (`omsi_vehicle::damage_spec`)
//! and reads or sets it from the scripts through the `Damage_*` variables (see
//! [`VehicleInstance::update_damage`]).

use super::*;
use omsi_geometry::damage::{Dent, Glass, KeepOut, Scratch, pane_island};
use omsi_model::{ParticleSystemDef, PsValue};
use omsi_vehicle::GlassKind;
use std::sync::atomic::{AtomicBool, Ordering};

mod faults;
mod kerbs;
pub use faults::{set_engine_damage, set_lamp_damage, set_steering_damage};
pub use kerbs::VehicleScuff;

static REALISTIC: AtomicBool = AtomicBool::new(true);

/// Turn the realistic damage on or off for every vehicle (the `realistic_damage` setting).
/// What is already broken stays broken.
pub fn set_realistic_damage(on: bool) {
    REALISTIC.store(on, Ordering::Relaxed);
}

pub fn realistic_damage() -> bool {
    REALISTIC.load(Ordering::Relaxed)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DynamicImpact {
    pub obstacle_id: i64,
    pub point: DVec3,
    pub push: DVec3,
    pub speed: f32,
    pub energy: f32,
    /// The striking vehicle's mass (kg): what the struck car's recoil is shared with.
    pub mass: f32,
}

/// A dent in one mesh (the dent in the mesh's own frame).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VehicleDent {
    pub mesh: usize,
    pub dent: Dent,
}

/// A scratch on one mesh (in the mesh's own frame).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VehicleScratch {
    pub mesh: usize,
    pub scratch: Scratch,
}

/// What the view changes on a vehicle's body.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BodyMark {
    Dent(VehicleDent),
    Scratch(VehicleScratch),
    /// A wheel rubbed along a kerb.
    Scuff(VehicleScuff),
    /// A shattered tempered pane fell out of its frame: the pane of the mesh round the
    /// point (the mesh's frame) is no longer drawn (a bus's windows may be one mesh).
    PaneLost {
        mesh: usize,
        point: Vec3,
    },
    /// Everything mended (a script's `Damage_Repair`): the model's own meshes again.
    Repaired,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BrokenGlass {
    pub mesh: usize,
    /// Where the pane was hit (the vehicle's frame).
    pub point: Vec3,
    pub energy: f32,
    pub glass: Glass,
    pub seed: u32,
}

/// A slide along something, drawn as one scratch when it ends or grows long.
#[derive(Debug, Clone, Copy)]
struct Scrape {
    /// Where the scratch starts and the way it runs (the vehicle's frame).
    from: Vec3,
    dir: Vec3,
    /// How far it has slid since `from`.
    length: f32,
    /// The last contact and the way into the body there.
    last: Vec3,
    into: Vec3,
    /// Seconds without contact.
    idle: f32,
}

/// The body rubbing along something, as it is heard.
#[derive(Debug, Clone, Copy)]
struct Rub {
    /// Where (the vehicle's frame) and how fast (m/s).
    at: Vec3,
    speed: f32,
    /// Seconds without contact.
    idle: f32,
}

/// The damage a vehicle carries. 0 is sound, 1 wrecked.
#[derive(Debug, Clone, Default)]
pub struct DamageState {
    /// The body by zone: front, rear, left, right.
    pub zones: [f32; 4],
    /// The engine (only where its place is known, see `omsi_vehicle::damage_spec`).
    pub engine: f32,
    /// Panes broken.
    pub panes: u32,
    faults: faults::Faults,
    scrape: Option<Scrape>,
    /// A kerb marked a wheel.
    scuffed: bool,
    /// The wheels a kerb can mark, looked up once.
    wheels: Option<Vec<kerbs::Wheel>>,
    rub: Option<Rub>,
    /// Shattered panes about to fall out: (mesh, seconds left, where it was hit).
    falling: Vec<(usize, f32, Vec3)>,
    /// A misfire: seconds of it left, seconds to the next.
    misfire: f32,
    misfire_wait: f32,
    rng: u32,
    seq: u32,
    scratches: u32,
    /// The engine smoke's emitter in `particles`, once there is smoke.
    smoke: Option<usize>,
    /// Emitters of falling glass crumbs added to `particles`.
    crumbs: u32,
    /// What was last written into the scripts' `Damage_Engine` (a script that changes it
    /// mends or breaks the engine).
    shown_engine: Option<f32>,
    /// The scripts' `Damage_*` variables, looked up once per variable table (see
    /// [`DAMAGE_VARS`]); every vehicle runs this each frame, and by name it was a dozen
    /// hash look-ups a car.
    vars: Option<(usize, [Option<omsi_script::VarId>; DAMAGE_VARS.len()])>,
}

/// How black an engine this damaged smokes (0..1): wholly well before it gives up, so that
/// the bus still drives and trails it.
fn burnt(engine: f32) -> f32 {
    ((engine - 0.25) / 0.35).clamp(0.0, 1.0)
}

/// The scripts' damage variables, lower case, in the order `update_damage` uses them.
const DAMAGE_VARS: [&str; 9] = [
    "damage_repair",
    "damage_engine",
    "damage_body",
    "damage_front",
    "damage_rear",
    "damage_left",
    "damage_right",
    "damage_glass",
    "damage_misfire",
];

impl DamageState {
    fn rand(&mut self) -> f32 {
        if self.rng == 0 {
            self.rng = 0x6d2b_79f5;
        }
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / (1u32 << 24) as f32
    }

    pub(super) fn any(&self) -> bool {
        self.engine > 0.0
            || self.panes > 0
            || self.scratches > 0
            || self.scuffed
            || self.body() > 0.0
            || self.faults.any()
    }

    /// Whether there is anything for `VehicleInstance::age_damage` to do.
    fn at_work(&self) -> bool {
        self.scrape.is_some()
            || self.rub.is_some()
            || !self.falling.is_empty()
            || self.engine > 0.0
            || self.smoke.is_some()
    }

    /// The worst of the body's zones.
    pub fn body(&self) -> f32 {
        self.zones.iter().copied().fold(0.0, f32::max)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ImpactZone {
    Front,
    Rear,
    Left,
    Right,
    Centre,
}

pub(super) fn impact_zone(point: Vec3, bb: [f32; 6]) -> ImpactZone {
    let (x, y) = (point.x - bb[3], point.y - bb[4]);
    if y >= bb[1] * 0.25 {
        ImpactZone::Front
    } else if y <= -bb[1] * 0.25 {
        ImpactZone::Rear
    } else if x < 0.0 {
        ImpactZone::Left
    } else if x > 0.0 {
        ImpactZone::Right
    } else {
        ImpactZone::Centre
    }
}

/// The names a keyword may know a mesh by: its `[mesh_ident]`, its file as the model names
/// it, and as it was found.
fn mesh_names(ty: &VehicleType, i: usize) -> [String; 3] {
    let Some(mesh) = ty.meshes.get(i) else {
        return Default::default();
    };
    let def = ty.model.meshes.get(mesh.def_index);
    [
        def.and_then(|d| d.mesh_ident.clone()).unwrap_or_default(),
        def.map(|d| d.file.clone()).unwrap_or_default(),
        mesh.file.to_string_lossy().into_owned(),
    ]
}

fn names_of(names: &[String; 3]) -> [&str; 3] {
    [&names[0], &names[1], &names[2]]
}

/// The box (least, greatest corner) mesh `i` takes in the vehicle's frame as it is posed.
pub(super) fn posed_box(v: &VehicleInstance, i: usize) -> Option<(Vec3, Vec3)> {
    let &(lo, hi) = v.ty.mesh_boxes.get(i)?;
    if lo == hi {
        return None;
    }
    let transform = v.mesh_transforms.get(i)?;
    let (mut a, mut b) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for x in [lo.x, hi.x] {
        for y in [lo.y, hi.y] {
            for z in [lo.z, hi.z] {
                let p = transform.transform_point3(Vec3::new(x, y, z));
                a = a.min(p);
                b = b.max(p);
            }
        }
    }
    Some((a, b))
}

fn segment_box_distance(from: Vec3, to: Vec3, (lo, hi): (Vec3, Vec3)) -> f32 {
    (0..=8)
        .map(|k| {
            let p = from.lerp(to, k as f32 / 8.0);
            p.distance(p.clamp(lo, hi))
        })
        .fold(f32::MAX, f32::min)
}

impl VehicleInstance {
    /// Hand a contact at `point` (world) with obstacle `o` to the AI vehicle it is, if it is
    /// one (a moving obstacle numbered -2 and below): with `energy` for a crash, none for a
    /// push (the bus leaning on the car). `mass` (kg): what strikes it.
    pub(super) fn hand_on(
        &mut self,
        point: DVec3,
        mass: f32,
        o: &crate::collision::Obb,
        hit: &crate::rigid::Impact,
        energy: f32,
    ) {
        if o.mass <= 0.0 || o.id > -2 {
            return;
        }
        self.hand_impact(DynamicImpact {
            obstacle_id: o.id,
            point,
            push: hit.push.as_dvec3(),
            speed: hit.speed,
            energy,
            mass,
        });
    }

    /// Drain collisions against moving vehicles so the traffic system can deliver each hit
    /// to its AI vehicle after the player's physics step.
    pub fn take_dynamic_impacts(&mut self) -> Vec<DynamicImpact> {
        std::mem::take(&mut self.dynamic_impacts)
    }

    /// Whether this vehicle takes the realistic damage now.
    pub fn damage_on(&self) -> bool {
        realistic_damage() && !self.ty.def.damage.off
    }

    /// The box the vehicle's body takes (its `[boundingbox]`, else its model's).
    pub(super) fn damage_box(&self) -> [f32; 6] {
        self.ty
            .body_box()
            .unwrap_or([2.5, 12.0, 3.0, 0.0, 0.0, 1.5])
    }

    /// Where the engine is (the vehicle's frame), when that is known and in the body.
    pub fn engine_place(&self) -> Option<Vec3> {
        let p = Vec3::from(self.ty.def.damage.engine_pos()?);
        let bb = self.damage_box();
        let (half, mid) = (
            Vec3::new(bb[0], bb[1], bb[2]) * 0.5,
            Vec3::new(bb[3], bb[4], bb[5]),
        );
        let lo = mid - half - Vec3::splat(1.0);
        let hi = mid + half + Vec3::splat(1.0);
        (p.cmpge(lo).all() && p.cmple(hi).all()).then_some(p)
    }

    /// Apply a collision to an AI vehicle. Its own scripts receive the usual OMSI collision
    /// event, and its body takes the blow.
    pub fn receive_dynamic_impact(&mut self, point: Vec3, push: Vec3, speed: f32, energy: f32) {
        if !point.is_finite()
            || !push.is_finite()
            || !speed.is_finite()
            || !energy.is_finite()
            || energy <= 0.0
        {
            return;
        }

        let bb = self
            .ty
            .def
            .bounding_box
            .unwrap_or([2.5, 12.0, 3.0, 0.0, 0.0, 1.5]);
        let zone = impact_zone(point, bb);
        let zone_id = match zone {
            ImpactZone::Front => 1.0,
            ImpactZone::Rear => 2.0,
            ImpactZone::Left => 3.0,
            ImpactZone::Right => 4.0,
            ImpactZone::Centre => 5.0,
        };
        self.set_var("AI_CollisionZone", zone_id);
        self.set_var("AI_CollisionSpeed", speed);
        self.host.coll_pos = point.to_array();
        self.host.coll_energy += energy / 1000.0;
        self.collided = true;
        self.last_crash += energy;
        self.last_impact = energy;
        self.crashes += 1;
        let mut into = push.normalize_or_zero();
        if into == Vec3::ZERO {
            // (into the body, the way the blow pushed: turned round, the rear of a car run
            // into from behind bulged out towards the bus)
            into = match zone {
                ImpactZone::Front => -Vec3::Y,
                ImpactZone::Rear => Vec3::Y,
                ImpactZone::Left => Vec3::X,
                ImpactZone::Right => -Vec3::X,
                ImpactZone::Centre => -Vec3::Z,
            };
        }
        self.take_hit_on_train(point, into, speed, energy, Vec3::ZERO);
    }

    /// A blow to this vehicle's body: at `point` (the vehicle's frame, x right, y forward,
    /// z up), `into` the body (unit), closing at `speed` (m/s) with `energy` (J), while the
    /// body slid past what it hit at `slide` (the vehicle's frame, m/s; zero for none).
    pub(super) fn take_hit(
        &mut self,
        point: Vec3,
        into: Vec3,
        speed: f32,
        energy: f32,
        slide: Vec3,
    ) {
        if !self.damage_on()
            || !point.is_finite()
            || !into.is_finite()
            || !(energy > 0.0)
            || !slide.is_finite()
        {
            return;
        }
        let into = into.normalize_or_zero();
        if into == Vec3::ZERO {
            return;
        }
        let spec = self.ty.def.damage.clone();
        self.damage.seq = self.damage.seq.wrapping_add(1);
        let seed = self
            .damage
            .seq
            .wrapping_mul(0x9e37_79b9)
            .wrapping_add(self.crashes.wrapping_mul(0x85eb_ca6b))
            ^ (point.x.to_bits().rotate_left(7) ^ point.y.to_bits());
        let bb = self.damage_box();
        let zone = match impact_zone(point, bb) {
            ImpactZone::Front => Some(0),
            ImpactZone::Rear => Some(1),
            ImpactZone::Left => Some(2),
            ImpactZone::Right => Some(3),
            ImpactZone::Centre => None,
        };
        if let Some(z) = zone {
            let z = &mut self.damage.zones[z];
            *z = (*z + energy / (400_000.0 * spec.stiffness)).min(1.0);
        }
        self.break_glass_for_impact(point, speed, energy);
        self.dent_at(point, into, energy, seed);
        self.break_lamps(point, energy, seed);
        self.bend_steering(point, energy, seed);
        if spec.scratches {
            let tangent = slide - into * slide.dot(into);
            self.damage.rub = Some(Rub {
                at: point,
                speed: tangent.length().max(speed),
                idle: 0.0,
            });
            if tangent.length() > 0.7 {
                // the contact runs back along the body the way the body slid past
                let length = (tangent.length() * 0.15).clamp(0.12, 1.6);
                let width = (0.02 + (energy / 50_000.0).sqrt() * 0.03).clamp(0.02, 0.12);
                let to = point - tangent.normalize() * length;
                self.scratch_at(point, to, -into, width, seed);
            } else if energy < 40_000.0 {
                // a knock with no slide rubs the paint round the spot, 20 to 40 cm, seldom level
                let across = into.cross(Vec3::Z).normalize_or_zero();
                let across = if across == Vec3::ZERO {
                    Vec3::X
                } else {
                    across
                };
                let part =
                    |shift: u32| (seed.wrapping_mul(0x9e37_79b9) >> shift & 0xff) as f32 / 255.0;
                let tilt = (part(24) - 0.5) * 0.7;
                let along = across * tilt.cos() + across.cross(into) * tilt.sin();
                let half = 0.1 + part(16) * 0.1;
                self.scratch_at(
                    point - along * half,
                    point + along * half,
                    -into,
                    0.035,
                    seed,
                );
            }
        }
        if let Some(engine) = self.engine_place() {
            let share = (-point.distance(engine) / 1.6).exp();
            let hurt = energy / (350_000.0 * spec.engine_toughness) * share;
            self.damage.engine = (self.damage.engine + hurt).min(1.0);
        }
    }

    /// Dent every mesh the blow reaches, by one field round the blow (see
    /// `omsi_geometry::damage::dent_offset`).
    fn dent_at(&mut self, point: Vec3, into: Vec3, energy: f32, seed: u32) {
        if energy < 3_000.0 {
            return;
        }
        let spec = &self.ty.def.damage;
        let max_depth = spec.max_depth.unwrap_or(0.35);
        let depth = ((energy / 100_000.0).sqrt() * 0.11 / spec.stiffness).min(max_depth);
        if depth < 0.006 {
            return;
        }
        let radius =
            ((0.3 + (energy / 60_000.0).sqrt() * 0.3) / spec.stiffness.sqrt()).clamp(0.25, 1.6);
        let cockpit = self.cockpit();
        for i in 0..self.ty.meshes.len() {
            let mesh = &self.ty.meshes[i];
            if !mesh.skin.is_empty() || is_shadow_mesh(&self.ty, i) || self.is_glass(i) {
                continue;
            }
            let names = mesh_names(&self.ty, i);
            if self.ty.def.damage.is_rigid(&names_of(&names)) {
                continue;
            }
            // (an empty mesh has no box; not `mesh_bounds`, which an AI-loaded type - every
            // AI car - leaves at zero)
            let Some(bx) = posed_box(self, i) else {
                continue;
            };
            if point.distance(point.clamp(bx.0, bx.1)) > radius {
                continue;
            }
            if cockpit.is_some_and(|(lo, hi)| lo.cmple(bx.0).all() && hi.cmpge(bx.1).all()) {
                continue;
            }
            let inverse = self.mesh_transforms[i].inverse();
            self.marks.push_back(BodyMark::Dent(VehicleDent {
                mesh: i,
                dent: Dent {
                    point: inverse.transform_point3(point),
                    push: inverse.transform_vector3(into).normalize_or_zero(),
                    depth,
                    radius,
                    max_depth,
                    seed,
                    keep: cockpit.map(|(lo, hi)| KeepOut {
                        to_vehicle: self.mesh_transforms[i],
                        lo,
                        hi,
                    }),
                },
            }));
        }
    }

    /// A scratch from `from` to `to` (the vehicle's frame) on the paint facing `outward`:
    /// laid on each mesh it passes over.
    fn scratch_at(&mut self, from: Vec3, to: Vec3, outward: Vec3, width: f32, seed: u32) {
        if self.damage.scratches >= 160 || from.distance(to) < 0.03 {
            return;
        }
        let mut near: Vec<(f32, usize)> = (0..self.ty.meshes.len())
            .filter(|&i| {
                self.ty.meshes[i].skin.is_empty()
                    && !is_shadow_mesh(&self.ty, i)
                    && !is_wheel(&self.ty, i)
                    && !self.is_glass(i)
            })
            .filter_map(|i| {
                let d = segment_box_distance(from, to, posed_box(self, i)?);
                (d <= 0.35).then_some((d, i))
            })
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.truncate(8);
        if near.is_empty() {
            return;
        }
        self.damage.scratches += 1;
        for (_, i) in near {
            let inverse = self.mesh_transforms[i].inverse();
            self.marks.push_back(BodyMark::Scratch(VehicleScratch {
                mesh: i,
                scratch: Scratch {
                    from: inverse.transform_point3(from),
                    to: inverse.transform_point3(to),
                    outward: inverse.transform_vector3(outward).normalize_or_zero(),
                    width,
                    seed,
                },
            }));
        }
    }

    /// A light contact while the body slides along something (a wall, a post, a car beside
    /// it): no crash, but a scratch that grows as long as the slide goes on.
    pub(super) fn scrape(&mut self, point: Vec3, into: Vec3, slide: Vec3) {
        if !self.damage_on() || !self.ty.def.damage.scratches || !point.is_finite() {
            return;
        }
        let into = into.normalize_or_zero();
        let tangent = slide - into * slide.dot(into);
        if tangent.length() < 0.8 || into == Vec3::ZERO {
            return;
        }
        self.damage.rub = Some(Rub {
            at: point,
            speed: tangent.length(),
            idle: 0.0,
        });
        let dir = -tangent.normalize();
        match self.damage.scrape.as_mut() {
            Some(s) if s.last.distance(point) < 0.8 && s.dir.dot(dir) > 0.7 => {
                s.last = point;
                s.into = into;
                s.idle = 0.0;
            }
            _ => {
                self.finish_scrape();
                self.damage.scrape = Some(Scrape {
                    from: point,
                    dir,
                    length: 0.0,
                    last: point,
                    into,
                    idle: 0.0,
                });
            }
        }
    }

    /// Where in the world the bodywork is being marked, and how fast it slides there (m/s): the
    /// fastest of the front and the coupled parts.
    pub fn rubbing(&self) -> Option<(DVec3, f32)> {
        let front = self
            .damage
            .rub
            .map(|r| (self.position, self.world_transform(), r));
        let parts = (self.trailers.iter())
            .filter_map(|t| Some((t.position, t.world_transform(), t.damage.rub?)));
        (front.into_iter().chain(parts))
            .map(|(origin, m, r)| (origin + m.transform_vector3(r.at).as_dvec3(), r.speed))
            .max_by(|a, b| a.1.total_cmp(&b.1))
    }

    fn finish_scrape(&mut self) {
        if let Some(s) = self.damage.scrape.take() {
            if s.length > 0.05 {
                self.draw_scrape(&s);
            }
        }
    }

    fn draw_scrape(&mut self, s: &Scrape) {
        let to = s.from + s.dir * s.length;
        self.damage.seq = self.damage.seq.wrapping_add(1);
        let seed = self.damage.seq.wrapping_mul(0x27d4_eb2d) ^ s.from.y.to_bits();
        self.scratch_at(s.from, to, -s.into, 0.045, seed);
    }

    /// The realistic damage's frame: the slide's scratch grown, shattered panes let fall,
    /// the engine's smoke and misfires, and the scripts' `Damage_*` variables.
    ///
    /// In an articulated bus the engine and the repair are the whole train's, the body's zones
    /// and the panes the front section's.
    ///
    /// | Variable | |
    /// |---|---|
    /// | `Damage_Engine` | 0 sound .. 1 wrecked; a script that sets it mends or breaks the engine |
    /// | `Damage_Body` | the worst of the body's zones, 0..1 |
    /// | `Damage_Front`, `Damage_Rear`, `Damage_Left`, `Damage_Right` | each zone, 0..1 |
    /// | `Damage_Glass` | panes broken |
    /// | `Damage_Misfire` | 1 while the engine misfires |
    /// | `Damage_Repair` | set it to 1 and everything is mended (it goes back to 0) |
    pub(super) fn update_damage(&mut self, dt: f32) {
        self.damage.faults.tick(dt);
        let table = std::sync::Arc::as_ptr(&self.var_index) as usize;
        let ids = match self.damage.vars {
            Some((t, ids)) if t == table => ids,
            _ => {
                let ids = DAMAGE_VARS.map(|n| self.var_index.get(n).copied());
                self.damage.vars = Some((table, ids));
                ids
            }
        };
        let read = |v: &Self, k: usize| ids[k].map(|i| v.state.vars[i as usize]);
        if read(self, 0).is_some_and(|v| v != 0.0) {
            if let Some(i) = ids[0] {
                self.state.vars[i as usize] = 0.0;
            }
            self.repair_damage();
        }
        if let (Some(shown), Some(now)) = (self.damage.shown_engine, read(self, 1)) {
            if (now - shown).abs() > 1e-4 && now.is_finite() {
                self.set_worst_engine(now.clamp(0.0, 1.0));
            }
        }
        self.age_damage(dt);
        self.scuff_wheels(dt);
        self.each_part(|v| {
            v.damage.faults.tick(dt);
            if v.damage.at_work() {
                v.age_damage(dt);
            }
        });
        // the scripts' view of it
        if ids.iter().all(Option::is_none) {
            return;
        }
        let d = &self.damage;
        let values = [
            None,
            Some(self.worst_engine()),
            Some(d.body()),
            Some(d.zones[0]),
            Some(d.zones[1]),
            Some(d.zones[2]),
            Some(d.zones[3]),
            Some(d.panes as f32),
            Some(if d.misfire > 0.0 { 1.0 } else { 0.0 }),
        ];
        for (id, value) in ids.iter().zip(values) {
            if let (Some(i), Some(x)) = (id, value) {
                self.state.vars[*i as usize] = x;
            }
        }
        if ids[1].is_some() {
            self.damage.shown_engine = Some(self.worst_engine());
        }
    }

    /// The slide's scratch, the falling panes and the engine of one body.
    fn age_damage(&mut self, dt: f32) {
        if let Some(r) = self.damage.rub.as_mut() {
            r.idle += dt;
            if r.idle > 0.2 {
                self.damage.rub = None;
            }
        }
        // the slide: drawn in lengths as it goes, ended when the contact is lost
        if let Some(mut s) = self.damage.scrape {
            s.idle += dt;
            s.length += self.physics.speed.abs() * dt;
            let bb = self.damage_box();
            let end = s.from + s.dir * s.length;
            let past = (end.y - bb[4]).abs() > bb[1] * 0.5 + 0.2;
            if s.idle > 0.2 || past {
                self.damage.scrape = Some(s);
                self.finish_scrape();
            } else if s.length >= 0.8 {
                self.draw_scrape(&s);
                s.from += s.dir * s.length;
                s.length = 0.0;
                self.damage.scrape = Some(s);
            } else {
                self.damage.scrape = Some(s);
            }
        }
        // shattered panes fall out of their frames
        if !self.damage.falling.is_empty() {
            let mut fallen = Vec::new();
            self.damage.falling.retain_mut(|(mesh, left, point)| {
                *left -= dt;
                if *left <= 0.0 {
                    fallen.push((*mesh, *point));
                    false
                } else {
                    true
                }
            });
            for (mesh, point) in fallen {
                let Some(transform) = self.mesh_transforms.get(mesh) else {
                    continue;
                };
                let local = transform.inverse().transform_point3(point);
                self.marks
                    .push_back(BodyMark::PaneLost { mesh, point: local });
                self.drop_crumbs(mesh, point);
            }
        }
        if self.engine_hurt() > 0.0 || self.damage.smoke.is_some() || self.damage.misfire > 0.0 {
            self.update_engine_damage(dt);
        }
    }

    /// Whether the realistic damage left anything to mend.
    pub fn has_damage(&self) -> bool {
        self.damage.any() || self.trailers.iter().any(|t| t.damage.any())
    }

    /// Mend everything: the body, the glass and the engine (the view restores the meshes).
    /// The workshop does it too (`repair`).
    pub fn repair_damage(&mut self) {
        self.mend();
        self.each_part(Self::mend);
    }

    fn mend(&mut self) {
        if let Some(i) = self.damage.smoke {
            if let Some(e) = self.particles.emitters.get_mut(i) {
                std::sync::Arc::make_mut(&mut e.def).freq =
                    (PsValue::Const(0.0), PsValue::Const(0.0));
            }
        }
        self.damage = DamageState {
            smoke: self.damage.smoke,
            rng: self.damage.rng,
            seq: self.damage.seq,
            crumbs: self.damage.crumbs,
            vars: self.damage.vars,
            ..Default::default()
        };
        for b in &mut self.glass_broken {
            *b = false;
        }
        self.broken_glass.clear();
        self.marks.clear();
        self.marks.push_back(BodyMark::Repaired);
    }

    /// How much of the scripts' wheel torque a damaged engine still gives: all of it while
    /// sound, less and less as it is hit, nothing once wrecked, and a stumble now and then
    /// when it misfires (below 0 then: it drags on the wheels).
    pub fn engine_torque_factor(&self) -> f32 {
        let h = self.engine_hurt();
        if h <= 0.0 {
            return 1.0;
        }
        if h >= 0.98 {
            return 0.0;
        }
        let base = if h < 0.2 {
            1.0 - h * 0.25
        } else {
            0.95 - (h - 0.2) * 1.05
        };
        let base = base.clamp(0.0, 1.0);
        // (a long one bucks: twice a second the drive comes back with a jolt)
        let left = self.damage.misfire;
        if left <= 0.0 {
            base
        } else if left > 0.3 && (left * 2.0).fract() < 0.5 {
            (base * 1.8).min(1.0)
        } else if self.physics.speed > 1.5 {
            // (cut off in gear, the engine holds the vehicle back)
            -0.5
        } else {
            0.0
        }
    }

    fn engine_running(&self) -> bool {
        self.var("engine_n")
            .or_else(|| self.var("motor_n"))
            .is_none_or(|n| n > 50.0)
    }

    fn update_engine_damage(&mut self, dt: f32) {
        let h = self.engine_hurt();
        let running = self.engine_running();
        // misfires: mostly a stumble, now and then a second or two without power
        if h > 0.3 && running {
            self.damage.misfire = (self.damage.misfire - dt).max(0.0);
            self.damage.misfire_wait -= dt;
            if self.damage.misfire_wait <= 0.0 {
                let r = self.damage.rand();
                self.damage.misfire = if r < 0.4 {
                    0.8 + 3.5 * r
                } else {
                    0.1 + 0.2 * r
                };
                let r = self.damage.rand();
                self.damage.misfire_wait = self.damage.misfire + (0.5 + 4.0 * r) * (1.5 - h);
            }
        } else {
            self.damage.misfire = 0.0;
        }
        // smoke out of the engine bay
        if h <= 0.25 && self.damage.smoke.is_none() {
            return;
        }
        let Some(engine) = self.engine_place() else {
            return;
        };
        let index = match self.damage.smoke {
            Some(i) if i < self.particles.emitters.len() => i,
            _ => {
                let (pos, dir) = self.smoke_outlet(engine);
                let i = self.particles.push(ParticleSystemDef {
                    pos: pos.to_array(),
                    dir: dir.to_array(),
                    velocity: (PsValue::Const(1.4), PsValue::Const(0.4)),
                    life: (PsValue::Const(5.0), PsValue::Const(1.0)),
                    brake: (PsValue::Const(0.97), PsValue::Const(0.01)),
                    gravity: (PsValue::Const(-0.09), PsValue::Const(0.02)),
                    size_start: (PsValue::Const(0.6), PsValue::Const(0.1)),
                    size_grow: (PsValue::Const(1.0), PsValue::Const(0.25)),
                    calc_dist: 400.0,
                    ..Default::default()
                });
                self.damage.smoke = Some(i);
                i
            }
        };
        let k = ((h - 0.25) / 0.75).clamp(0.0, 1.0);
        let freq = if h <= 0.25 {
            0.0
        } else {
            let puff = if self.damage.misfire > 0.0 { 1.5 } else { 1.0 };
            (2.0 + 16.0 * k) * if running { puff } else { 0.35 }
        };
        // grey wisps (oil on the hot exhaust) going to thick black smoke
        let burnt = burnt(h);
        let grey = 0.4 - 0.38 * burnt;
        let def = std::sync::Arc::make_mut(&mut self.particles.emitters[index].def);
        def.freq = (PsValue::Const(freq), PsValue::Const(0.0));
        def.rgb = [
            (PsValue::Const(grey), PsValue::Const(0.0)),
            (PsValue::Const(grey), PsValue::Const(0.0)),
            (PsValue::Const(grey * 0.97), PsValue::Const(0.0)),
        ];
        def.alpha_initial = (PsValue::Const(0.3 + 0.7 * burnt), PsValue::Const(0.08));
        def.alpha_final = (PsValue::Const(0.0), PsValue::Const(0.0));
    }

    /// A damaged engine's puffs of this frame are thicker, and its exhaust's black.
    pub(super) fn blacken_smoke(&mut self) {
        let burnt = burnt(self.engine_hurt());
        if burnt <= 0.0 {
            return;
        }
        let own = self.damage.smoke;
        for (i, e) in self.particles.emitters.iter_mut().enumerate() {
            let exhaust = crate::particles::is_exhaust(&e.def);
            if !exhaust && Some(i) != own {
                continue;
            }
            for p in e.particles.iter_mut().filter(|p| p.age == 0.0) {
                if exhaust {
                    p.color = p.color.map(|c| c + (0.03 - c) * burnt);
                }
                let thick = if exhaust { 2.5 } else { 3.5 };
                p.dense = 1.0 + thick * burnt;
            }
        }
    }

    /// Where a damaged engine's smoke leaves the body: the file's `[damage_smoke]`, else
    /// out of the end whose third of the body the engine is in (its hatch, its grille),
    /// else from under the side. Always outside: the body would hide it.
    fn smoke_outlet(&self, engine: Vec3) -> (Vec3, Vec3) {
        if let Some(p) = self.ty.def.damage.smoke {
            return (Vec3::from(p), Vec3::Z);
        }
        let bb = self.damage_box();
        let (front, rear) = (bb[4] + bb[1] * 0.5, bb[4] - bb[1] * 0.5);
        let bottom = bb[5] - bb[2] * 0.5;
        let third = bb[1] / 3.0;
        if engine.y < rear + third {
            (
                Vec3::new(engine.x, rear - 0.05, engine.z),
                Vec3::new(0.0, -0.35, 1.0).normalize(),
            )
        } else if engine.y > front - third {
            (
                Vec3::new(engine.x, front + 0.05, engine.z),
                Vec3::new(0.0, 0.35, 1.0).normalize(),
            )
        } else {
            let side = if engine.x < 0.0 { -1.0 } else { 1.0 };
            (
                Vec3::new(bb[3] + side * (bb[0] * 0.5 + 0.05), engine.y, bottom + 0.15),
                Vec3::new(side * 0.35, 0.0, 1.0).normalize(),
            )
        }
    }

    /// A pane that fell: its crumbs drop from all of it, on with the vehicle and a little
    /// outwards, and stay on the road for a while.
    fn drop_crumbs(&mut self, mesh: usize, point: Vec3) {
        if self.damage.crumbs >= 16 {
            return;
        }
        // (of a dropped mesh of all the windows only the place that was hit is known)
        let around = |(lo, hi): (Vec3, Vec3)| {
            let at = point.clamp(lo, hi);
            ((at - 0.5).max(lo), (at + 0.5).min(hi))
        };
        let (lo, hi) = self
            .struck_pane_box(mesh, point)
            .or_else(|| posed_box(self, mesh).map(around))
            .unwrap_or((point, point));
        let middle = (lo + hi) * 0.5;
        let (bb, size) = (self.damage_box(), hi - lo);
        let out = if size.x < size.y {
            Vec3::X * (middle.x - bb[3]).signum()
        } else {
            Vec3::Y * (middle.y - bb[4]).signum()
        };
        let throw = out * 0.6 + Vec3::new(0.0, self.physics.speed, -0.3);
        let c = PsValue::Const;
        self.damage.crumbs += 1;
        self.particles.push(ParticleSystemDef {
            pos: middle.to_array(),
            spread: ((hi - lo) * 0.5).to_array(),
            dir: throw.to_array(),
            velocity: (c(throw.length()), c(0.7)),
            burst: Some((c(90.0), c(10.0))),
            life: (c(120.0), c(30.0)),
            brake: (c(1.0), c(0.0)),
            gravity: (c(1.0), c(0.0)),
            size_start: (c(0.12), c(0.04)),
            alpha_initial: (c(1.0), c(0.0)),
            rgb: [(c(0.8), c(0.05)), (c(0.9), c(0.05)), (c(0.88), c(0.05))],
            calc_dist: 200.0,
            glass: true,
            ..Default::default()
        });
    }

    /// The crumbs set off this frame land on what is under them: the plane the wheels stand
    /// on runs under a pavement.
    pub(super) fn find_crumbs_ground(&self, set: &mut crate::particles::ParticleSet) {
        let Some(contact) = &self.contact else {
            return;
        };
        for e in set.emitters.iter_mut().filter(|e| e.def.glass) {
            for p in e.particles.iter_mut().filter(|p| p.age == 0.0) {
                let fall = (2.0 * (p.pos.z - p.ground).clamp(0.0, 5.0) / 9.81).sqrt();
                let at = p.pos + p.vel.as_dvec3() * fall;
                if let Some(z) = contact.probe(at.x, at.y, p.ground + 0.5).below {
                    p.ground = z;
                }
            }
        }
    }

    /// Whether mesh `i` is glass that breaks (by its name, or the file's `[damage_glass]`).
    pub(super) fn is_glass(&self, i: usize) -> bool {
        self.glass_of(i, None).is_some()
    }

    /// How mesh `i` breaks, if it is glass: as the file's `[damage_glass]` says, else a
    /// windscreen (by its name, or a pane facing forward at the front) is laminated and any
    /// other pane tempered. With `hit` (the vehicle's frame) the pane struck there decides:
    /// all the windows of a bus may be one mesh.
    fn glass_of(&self, i: usize, hit: Option<Vec3>) -> Option<Glass> {
        let mesh = self.ty.meshes.get(i)?;
        let names = mesh_names(&self.ty, i);
        match self.ty.def.damage.glass_kind(&names_of(&names)) {
            GlassKind::None => return None,
            GlassKind::Laminated => return Some(Glass::Laminated),
            GlassKind::Tempered => return Some(Glass::Tempered),
            GlassKind::Auto => {}
        }
        if !is_glass_mesh(&self.ty, mesh) {
            return None;
        }
        let lower = names
            .iter()
            .map(|n| n.to_ascii_lowercase())
            .collect::<Vec<_>>();
        let windscreen = [
            "windshield",
            "windscreen",
            "windschutz",
            "frontscheibe",
            "frontfenster",
            "front_window",
            "frontglas",
            "scheibe_vorn",
            "fenster_vorn",
        ];
        if lower
            .iter()
            .any(|n| windscreen.iter().any(|w| n.contains(w)))
        {
            return Some(Glass::Laminated);
        }
        let bb = self.damage_box();
        let faces_ahead = |(lo, hi): (Vec3, Vec3)| {
            let size = hi - lo;
            let mid = (lo + hi) * 0.5;
            mid.y > bb[4] + bb[1] * 0.35 && size.y < size.x * 0.6 && size.x > 0.8
        };
        let windscreen = posed_box(self, i).is_some_and(faces_ahead)
            || hit
                .and_then(|p| self.struck_pane_box(i, p))
                .is_some_and(faces_ahead);
        Some(if windscreen {
            Glass::Laminated
        } else {
            Glass::Tempered
        })
    }

    /// The box of the pane of mesh `i` nearest to `point` (both in the vehicle's frame).
    /// None for an AI vehicle's dropped mesh: a crash does not wait for its file.
    fn struck_pane_box(&self, i: usize, point: Vec3) -> Option<(Vec3, Vec3)> {
        if self.ty.mesh_dropped(i) {
            return None;
        }
        let data = self.ty.mesh_data(i)?;
        let transform = self.mesh_transforms.get(i)?;
        pane_island(&data, transform.inverse().transform_point3(point))
            .into_iter()
            .flat_map(|t| &data.indices[t * 3..t * 3 + 3])
            .map(|&k| transform.transform_point3(data.positions[k as usize]))
            .fold(None, |b, p| {
                let (lo, hi) = b.unwrap_or((p, p));
                Some((lo.min(p), hi.max(p)))
            })
    }

    pub(super) fn break_glass_for_impact(&mut self, point: Vec3, speed: f32, energy: f32) {
        if !self.damage_on() || speed < 4.0 || energy < 12_000.0 {
            return;
        }
        let influence_radius = (0.45 + (energy / 100_000.0).sqrt() * 0.45).clamp(0.6, 1.5);
        let nearby = (0..self.ty.meshes.len())
            .filter_map(|i| {
                if self.glass_broken.get(i).copied().unwrap_or(true) {
                    return None;
                }
                let bx = posed_box(self, i)?;
                let distance = point.distance_squared(point.clamp(bx.0, bx.1));
                if distance > influence_radius * influence_radius {
                    return None;
                }
                Some((i, self.glass_of(i, Some(point))?))
            })
            .collect::<Vec<_>>();
        // a tempered pane mostly lets go of its frame a moment after it crumbles (one draw a
        // blow: a pane's inner and outer faces are often two meshes and must fall together)
        let falls = self.damage.rand() < 0.7;
        let delay = 0.25 + 0.9 * self.damage.rand();
        for (i, glass) in nearby {
            self.glass_broken[i] = true;
            self.damage.panes += 1;
            let seed = (i as u32).wrapping_mul(0x9e37_79b9) ^ self.damage.seq;
            self.broken_glass.push_back(BrokenGlass {
                mesh: i,
                point,
                energy,
                glass,
                seed,
            });
            if glass == Glass::Tempered && falls {
                self.damage.falling.push((i, delay, point));
            }
        }
    }

    /// Take the glass panes broken by an accident for per-instance visual shattering.
    pub fn take_broken_glass(&mut self) -> Vec<BrokenGlass> {
        std::mem::take(&mut self.broken_glass).into()
    }

    /// Drain the new dents, scratches and fallen panes so the app can apply them to this
    /// instance's private render meshes.
    pub fn take_body_marks(&mut self) -> Vec<BodyMark> {
        std::mem::take(&mut self.marks).into()
    }
}

// (a wheel is one mesh, tyre and rim: a mark would run across both)
fn is_wheel(ty: &VehicleType, mesh: usize) -> bool {
    let def = &ty.model.meshes[ty.meshes[mesh].def_index];
    def.animations.iter().any(|a| {
        a.variable
            .to_ascii_lowercase()
            .starts_with("wheel_rotation_")
    })
}

pub(super) fn is_glass_mesh(ty: &VehicleType, mesh: &VehicleMesh) -> bool {
    let Some(def) = ty.model.meshes.get(mesh.def_index) else {
        return false;
    };
    let looks_like_glass = |text: &str| {
        let text = text.to_ascii_lowercase();
        [
            "glass",
            "glas",
            "fenster",
            "scheibe",
            "window",
            "windshield",
            "windscreen",
        ]
        .iter()
        .any(|word| text.contains(word))
    };
    if def
        .mesh_ident
        .as_deref()
        .is_some_and(|name| looks_like_glass(name))
        || looks_like_glass(&def.file)
        || looks_like_glass(&mesh.file.to_string_lossy())
    {
        return true;
    }
    if mesh.materials.len().max(def.materials.len()) > 1 {
        return false;
    }
    mesh.materials.iter().any(|m| looks_like_glass(&m.texture))
        || def.materials.iter().any(|m| looks_like_glass(&m.texture))
}

#[cfg(test)]
mod tests;
