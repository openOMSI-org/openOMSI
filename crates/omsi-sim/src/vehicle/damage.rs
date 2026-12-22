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

/// The damage a vehicle carries. 0 is sound, 1 wrecked.
#[derive(Debug, Clone, Default)]
pub struct DamageState {
    /// The body by zone: front, rear, left, right.
    pub zones: [f32; 4],
    /// The engine (only where its place is known, see `omsi_vehicle::damage_spec`).
    pub engine: f32,
    /// Panes broken.
    pub panes: u32,
    scrape: Option<Scrape>,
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
    /// Hand a contact of the rigid body `rb` with obstacle `o` to the AI vehicle it is, if it
    /// is one (a moving obstacle numbered -2 and below): with `energy` for a crash, none for a
    /// push (the bus leaning on the car).
    pub(super) fn hand_on(
        &mut self,
        rb: &crate::rigid::RigidBody,
        o: &crate::collision::Obb,
        hit: &crate::rigid::Impact,
        energy: f32,
    ) {
        if o.mass <= 0.0 || o.id > -2 {
            return;
        }
        let point = rb.position + rb.orientation.mul_vec3(hit.point - rb.cog).as_dvec3();
        self.dynamic_impacts.push(DynamicImpact {
            obstacle_id: o.id,
            point,
            push: hit.push.as_dvec3(),
            speed: hit.speed,
            energy,
            mass: self.physics.mass_kg,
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
        self.take_hit(point, into, speed, energy, Vec3::ZERO);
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
        if spec.scratches {
            let tangent = slide - into * slide.dot(into);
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
    /// | Variable | |
    /// |---|---|
    /// | `Damage_Engine` | 0 sound .. 1 wrecked; a script that sets it mends or breaks the engine |
    /// | `Damage_Body` | the worst of the body's zones, 0..1 |
    /// | `Damage_Front`, `Damage_Rear`, `Damage_Left`, `Damage_Right` | each zone, 0..1 |
    /// | `Damage_Glass` | panes broken |
    /// | `Damage_Misfire` | 1 while the engine misfires |
    /// | `Damage_Repair` | set it to 1 and everything is mended (it goes back to 0) |
    pub(super) fn update_damage(&mut self, dt: f32) {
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
                self.damage.engine = now.clamp(0.0, 1.0);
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
        if self.damage.engine > 0.0 || self.damage.smoke.is_some() || self.damage.misfire > 0.0 {
            self.update_engine_damage(dt);
        }
        // the scripts' view of it
        if ids.iter().all(Option::is_none) {
            return;
        }
        let d = &self.damage;
        let values = [
            None,
            Some(d.engine),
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
            self.damage.shown_engine = Some(self.damage.engine);
        }
    }

    /// Whether the realistic damage left anything to mend.
    pub fn has_damage(&self) -> bool {
        let d = &self.damage;
        d.engine > 0.0 || d.panes > 0 || d.scratches > 0 || d.body() > 0.0
    }

    /// Mend everything: the body, the glass and the engine (the view restores the meshes).
    /// The workshop does it too (`repair`).
    pub fn repair_damage(&mut self) {
        if let Some(i) = self.damage.smoke {
            if let Some(e) = self.particles.emitters.get_mut(i) {
                e.def.freq = (PsValue::Const(0.0), PsValue::Const(0.0));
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
    /// when it misfires.
    pub fn engine_torque_factor(&self) -> f32 {
        if !self.damage_on() || self.damage.engine <= 0.0 {
            return 1.0;
        }
        let h = self.damage.engine;
        if h >= 0.98 {
            return 0.0;
        }
        let base = if h < 0.2 {
            1.0 - h * 0.25
        } else {
            0.95 - (h - 0.2) * 1.05
        };
        let base = base.clamp(0.0, 1.0);
        if self.damage.misfire > 0.0 {
            base * 0.25
        } else {
            base
        }
    }

    fn engine_running(&self) -> bool {
        self.var("engine_n")
            .or_else(|| self.var("motor_n"))
            .is_none_or(|n| n > 50.0)
    }

    fn update_engine_damage(&mut self, dt: f32) {
        let h = if self.damage_on() {
            self.damage.engine
        } else {
            0.0
        };
        let running = self.engine_running();
        // misfires
        if h > 0.45 && running {
            self.damage.misfire = (self.damage.misfire - dt).max(0.0);
            self.damage.misfire_wait -= dt;
            if self.damage.misfire_wait <= 0.0 {
                let r = self.damage.rand();
                self.damage.misfire = 0.08 + 0.17 * r;
                let r = self.damage.rand();
                self.damage.misfire_wait = (0.3 + 2.7 * r) * (1.4 - h);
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
                    velocity: (PsValue::Const(0.9), PsValue::Const(0.4)),
                    life: (PsValue::Const(3.5), PsValue::Const(1.0)),
                    brake: (PsValue::Const(0.97), PsValue::Const(0.01)),
                    gravity: (PsValue::Const(-0.06), PsValue::Const(0.02)),
                    size_start: (PsValue::Const(0.3), PsValue::Const(0.1)),
                    size_grow: (PsValue::Const(0.75), PsValue::Const(0.25)),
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
            (2.0 + 14.0 * k) * if running { 1.0 } else { 0.35 }
        };
        // light grey wisps (oil on the hot exhaust) going to thick black smoke
        let grey = 0.62 - 0.54 * k;
        let def = &mut self.particles.emitters[index].def;
        def.freq = (PsValue::Const(freq), PsValue::Const(0.0));
        def.rgb = [
            (PsValue::Const(grey), PsValue::Const(0.03)),
            (PsValue::Const(grey), PsValue::Const(0.03)),
            (PsValue::Const(grey * 0.97), PsValue::Const(0.03)),
        ];
        def.alpha_initial = (PsValue::Const(0.3 + 0.45 * k), PsValue::Const(0.08));
        def.alpha_final = (PsValue::Const(0.0), PsValue::Const(0.0));
    }

    /// Where a damaged engine's smoke leaves the body: the file's `[damage_smoke]`, else
    /// out of the end of the body an engine sits near (its hatch, its grille), else from
    /// under the floor over it.
    fn smoke_outlet(&self, engine: Vec3) -> (Vec3, Vec3) {
        if let Some(p) = self.ty.def.damage.smoke {
            return (Vec3::from(p), Vec3::Z);
        }
        let bb = self.damage_box();
        let (front, rear) = (bb[4] + bb[1] * 0.5, bb[4] - bb[1] * 0.5);
        let bottom = bb[5] - bb[2] * 0.5;
        if rear + 1.8 > engine.y {
            (
                Vec3::new(engine.x, rear + 0.1, engine.z),
                Vec3::new(0.0, -0.35, 1.0).normalize(),
            )
        } else if front - 1.8 < engine.y {
            (
                Vec3::new(engine.x, front - 0.1, engine.z),
                Vec3::new(0.0, 0.35, 1.0).normalize(),
            )
        } else {
            (
                Vec3::new(engine.x, engine.y, bottom + 0.15),
                Vec3::new(0.3, 0.0, -0.2).normalize(),
            )
        }
    }

    /// A pane that fell: its crumbs drop and scatter.
    fn drop_crumbs(&mut self, mesh: usize, point: Vec3) {
        if self.damage.crumbs >= 16 {
            return;
        }
        // (where the pane was hit: of a mesh of all the windows, the box's middle is none)
        let at = posed_box(self, mesh).map_or(point, |(lo, hi)| point.clamp(lo, hi));
        self.damage.crumbs += 1;
        self.particles.push(ParticleSystemDef {
            pos: at.to_array(),
            dir: [0.0, 0.0, -1.0],
            velocity: (PsValue::Const(0.9), PsValue::Const(0.7)),
            velocity_all_round: true,
            freq: (PsValue::Const(0.0), PsValue::Const(0.0)),
            burst: Some((PsValue::Const(60.0), PsValue::Const(15.0))),
            life: (PsValue::Const(1.3), PsValue::Const(0.4)),
            brake: (PsValue::Const(1.0), PsValue::Const(0.0)),
            gravity: (PsValue::Const(1.0), PsValue::Const(0.0)),
            size_start: (PsValue::Const(0.018), PsValue::Const(0.008)),
            size_grow: (PsValue::Const(0.0), PsValue::Const(0.0)),
            alpha_initial: (PsValue::Const(0.85), PsValue::Const(0.1)),
            alpha_final: (PsValue::Const(0.6), PsValue::Const(0.0)),
            rgb: [
                (PsValue::Const(0.78), PsValue::Const(0.05)),
                (PsValue::Const(0.86), PsValue::Const(0.05)),
                (PsValue::Const(0.86), PsValue::Const(0.05)),
            ],
            calc_dist: 200.0,
            ..Default::default()
        });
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
            // a tempered pane mostly lets go of its frame a moment after it crumbles
            if glass == Glass::Tempered && self.damage.rand() < 0.7 {
                let delay = 0.25 + 0.9 * self.damage.rand();
                self.damage.falling.push((i, delay, point));
            }
        }
    }

    /// Take the glass panes broken by an accident for per-instance visual shattering.
    pub fn take_broken_glass(&mut self) -> Vec<BrokenGlass> {
        std::mem::take(&mut self.broken_glass).into()
    }

    /// The oldest pane still waiting in [`Self::take_broken_glass`]'s list, taken off it.
    pub fn next_broken_glass(&mut self) -> Option<BrokenGlass> {
        self.broken_glass.pop_front()
    }

    /// The oldest mark still waiting in [`Self::take_body_marks`]'s list, taken off it.
    pub fn next_body_mark(&mut self) -> Option<BodyMark> {
        self.marks.pop_front()
    }

    /// Drain the new dents, scratches and fallen panes so the app can apply them to this
    /// instance's private render meshes.
    pub fn take_body_marks(&mut self) -> Vec<BodyMark> {
        std::mem::take(&mut self.marks).into()
    }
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
mod tests {
    use super::*;
    use crate::vehicle::tests::coupling_test_type;

    fn add_mesh(ty: &mut VehicleType, file: &str, lo: Vec3, hi: Vec3) {
        let def_index = ty.model.meshes.len();
        ty.model.meshes.push(omsi_model::MeshDef {
            file: file.into(),
            ..Default::default()
        });
        ty.meshes.push(VehicleMesh {
            def_index,
            data: MeshData::default(),
            file: PathBuf::from(file),
            stamp: 0,
            materials: Vec::new(),
            overrides: Vec::new(),
            pivot: Mat4::IDENTITY,
            viewpoint: 0,
            skin: Vec::new(),
            keep_winding: false,
        });
        ty.mesh_bounds.push((Vec3::ZERO, 0.0));
        ty.mesh_boxes.push((lo, hi));
    }

    fn bare_type() -> Arc<VehicleType> {
        let mut ty = coupling_test_type(None);
        let t = Arc::get_mut(&mut ty).unwrap();
        t.def.bounding_box = Some([2.5, 12.0, 3.0, 0.0, 0.0, 1.5]);
        t.model.meshes.clear();
        t.meshes.clear();
        t.mesh_bounds.clear();
        t.mesh_boxes.clear();
        ty
    }

    fn dents(marks: &[BodyMark]) -> Vec<VehicleDent> {
        marks
            .iter()
            .filter_map(|m| match m {
                BodyMark::Dent(d) => Some(*d),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn ai_impact_points_are_classified_by_body_zone() {
        let bb = [2.0, 4.0, 2.0, 0.0, 0.0, 1.0];
        assert_eq!(impact_zone(Vec3::new(0.0, 1.1, 0.5), bb), ImpactZone::Front);
        assert_eq!(impact_zone(Vec3::new(0.0, -1.1, 0.5), bb), ImpactZone::Rear);
        assert_eq!(impact_zone(Vec3::new(-0.8, 0.0, 0.5), bb), ImpactZone::Left);
        assert_eq!(impact_zone(Vec3::new(0.8, 0.0, 0.5), bb), ImpactZone::Right);
        assert_eq!(
            impact_zone(Vec3::new(0.0, 0.0, 0.5), bb),
            ImpactZone::Centre
        );
    }

    #[test]
    fn ai_dynamic_impact_records_script_collision_state() {
        let mut v = VehicleInstance::new(
            coupling_test_type(None),
            VehicleHost::new(Default::default()),
        );
        v.receive_dynamic_impact(Vec3::new(-0.7, 0.0, 0.6), Vec3::X, 4.0, 20_000.0);
        assert!(v.collided);
        assert_eq!(v.host.coll_pos, [-0.7, 0.0, 0.6]);
        assert_eq!(v.host.coll_energy, 20.0);
        assert_eq!(v.last_impact, 20_000.0);
        assert_eq!(v.crashes, 1);
    }

    /// An AI car (its type loaded without CPU meshes: no bounding spheres) run into from
    /// behind gets a dent in its body, pushed in the way the blow went - in every mesh the
    /// blow reaches, by the same field, and in none it does not.
    #[test]
    fn an_ai_car_hit_from_behind_is_dented_inwards() {
        let mut ty = bare_type();
        let t = Arc::get_mut(&mut ty).unwrap();
        add_mesh(
            t,
            "body.o3d",
            Vec3::new(-1.2, -6.0, 0.3),
            Vec3::new(1.2, 6.0, 3.0),
        );
        add_mesh(
            t,
            "bumper_rear.o3d",
            Vec3::new(-1.2, -6.1, 0.3),
            Vec3::new(1.2, -5.8, 0.7),
        );
        add_mesh(
            t,
            "mirror.o3d",
            Vec3::new(1.2, 5.5, 2.0),
            Vec3::new(1.5, 5.8, 2.4),
        );
        let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
        v.receive_dynamic_impact(Vec3::new(0.0, -6.0, 0.6), Vec3::Y, 10.0, 50_000.0);
        let dents = dents(&v.take_body_marks());
        assert_eq!(dents.len(), 2, "{dents:?}");
        assert!(dents.iter().all(|d| d.dent.push.y > 0.99), "{dents:?}");
        assert!(dents.iter().all(|d| d.mesh < 2));
        assert_eq!(dents[0].dent.depth, dents[1].dent.depth);
    }

    #[test]
    fn a_vehicle_that_refuses_damage_takes_none() {
        let mut ty = bare_type();
        let t = Arc::get_mut(&mut ty).unwrap();
        t.def.damage.off = true;
        add_mesh(
            t,
            "body.o3d",
            Vec3::new(-1.2, -6.0, 0.3),
            Vec3::new(1.2, 6.0, 3.0),
        );
        add_mesh(
            t,
            "windscreen.o3d",
            Vec3::new(-1.1, 5.9, 1.0),
            Vec3::new(1.1, 6.0, 2.6),
        );
        let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
        v.receive_dynamic_impact(Vec3::new(0.0, 6.0, 1.5), -Vec3::Y, 12.0, 300_000.0);
        assert!(v.take_body_marks().is_empty());
        assert!(v.take_broken_glass().is_empty());
        assert!(v.collided, "the collision scripts run as ever");
    }

    #[test]
    fn a_windscreen_is_laminated_and_a_side_window_tempered() {
        let mut ty = bare_type();
        let t = Arc::get_mut(&mut ty).unwrap();
        add_mesh(
            t,
            "front_glass.o3d",
            Vec3::new(-1.1, 5.9, 1.0),
            Vec3::new(1.1, 6.0, 2.6),
        );
        add_mesh(
            t,
            "fenster_rechts.o3d",
            Vec3::new(1.2, 3.0, 1.2),
            Vec3::new(1.25, 5.0, 2.5),
        );
        add_mesh(
            t,
            "glass_door.o3d",
            Vec3::new(1.2, 4.0, 0.4),
            Vec3::new(1.25, 5.0, 2.5),
        );
        t.def
            .damage
            .glass
            .push(("glass_door.o3d".into(), GlassKind::None));
        let v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
        assert_eq!(v.glass_of(0, None), Some(Glass::Laminated));
        assert_eq!(v.glass_of(1, None), Some(Glass::Tempered));
        assert_eq!(v.glass_of(2, None), None);
    }

    #[test]
    fn the_windscreen_of_a_mesh_of_all_windows_cracks_and_stays() {
        let mut ty = bare_type();
        let t = Arc::get_mut(&mut ty).unwrap();
        add_mesh(
            t,
            "windows.o3d",
            Vec3::new(-1.2, -6.0, 1.0),
            Vec3::new(1.2, 6.0, 2.6),
        );
        let quad = |a: Vec3, b: Vec3| {
            [
                a,
                Vec3::new(b.x, b.y, a.z),
                b,
                a,
                b,
                Vec3::new(a.x, a.y, b.z),
            ]
        };
        let front = quad(Vec3::new(-1.1, 6.0, 1.0), Vec3::new(1.1, 6.0, 2.6));
        let side = quad(Vec3::new(1.2, 3.0, 1.2), Vec3::new(1.2, 5.0, 2.5));
        let positions = [front, side].concat();
        t.meshes[0].data = MeshData {
            normals: vec![Vec3::Z; positions.len()],
            uvs: vec![glam::Vec2::ZERO; positions.len()],
            indices: (0..positions.len() as u32).collect(),
            ranges: vec![(0, positions.len() as u32, 0)],
            positions,
            one_sided: false,
        };
        let struck = |point: Vec3| {
            let mut v = VehicleInstance::new(ty.clone(), VehicleHost::new(Default::default()));
            v.break_glass_for_impact(point, 9.0, 30_000.0);
            v
        };
        let mut v = struck(Vec3::new(-1.0, 6.0, 0.9));
        assert_eq!(v.take_broken_glass()[0].glass, Glass::Laminated);
        assert!(
            v.damage.falling.is_empty(),
            "a windscreen stays in its frame"
        );
        let mut v = struck(Vec3::new(1.2, 4.0, 1.1));
        assert_eq!(v.take_broken_glass()[0].glass, Glass::Tempered);
    }

    #[test]
    fn the_drivers_place_is_round_the_wheel_on_either_side() {
        for side in [-1.0f32, 1.0] {
            let mut ty = bare_type();
            let t = Arc::get_mut(&mut ty).unwrap();
            let boxed = |x: f32, y: f32, z: f32, half: Vec3| {
                let c = Vec3::new(x * side, y, z);
                (c - half, c + half)
            };
            let (lo, hi) = boxed(0.7, 5.2, 1.4, Vec3::new(0.25, 0.25, 0.08));
            add_mesh(t, "a.o3d", lo, hi);
            // a dashboard deeper than usual, up to the windscreen
            let (lo, hi) = boxed(0.6, 5.45, 1.4, Vec3::new(0.6, 0.4, 0.5));
            add_mesh(t, "b.o3d", lo, hi);
            add_mesh(
                t,
                "c.o3d",
                Vec3::new(-1.25, -6.0, 0.2),
                Vec3::new(1.25, 6.0, 3.0),
            );
            let bare = VehicleInstance::new(ty.clone(), VehicleHost::new(Default::default()));
            assert_eq!(bare.cockpit(), None, "a car with no wheel to turn");
            let t = Arc::make_mut(&mut ty);
            let def = t.meshes[0].def_index;
            t.model.meshes[def].animations.push(omsi_model::Animation {
                kind: Some(omsi_model::AnimKind::Rot),
                variable: "Axle_Steering_0_L".into(),
                factor: 1450.0,
                ..Default::default()
            });
            let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
            let (lo, hi) = v.cockpit().unwrap();
            assert!((hi.y - 5.85).abs() < 1e-3, "{hi:?}");
            assert!(lo.x >= -1.23 && hi.x <= 1.23 && (lo.x + hi.x) * side > 0.0);
            v.dent_at(Vec3::new(0.7 * side, 6.0, 1.4), -Vec3::Y, 900_000.0, 1);
            let dents = dents(&v.take_body_marks());
            assert_eq!(dents.iter().map(|d| d.mesh).collect::<Vec<_>>(), [2]);
            assert!(dents[0].dent.keep.is_some());
        }
    }

    #[test]
    fn marks_taken_one_by_one_keep_their_order_and_wait() {
        let mut v = VehicleInstance::new(bare_type(), VehicleHost::new(Default::default()));
        let lost = |mesh| BodyMark::PaneLost {
            mesh,
            point: Vec3::ZERO,
        };
        v.marks.extend([lost(3), lost(1), lost(2)]);
        assert_eq!(v.next_body_mark(), Some(lost(3)));
        assert_eq!(v.take_body_marks(), [lost(1), lost(2)]);
        assert_eq!(v.next_body_mark(), None);
        assert!(v.next_broken_glass().is_none());
    }

    #[test]
    fn a_severe_accident_marks_named_glass_meshes_broken_once() {
        let mut ty = bare_type();
        let t = Arc::get_mut(&mut ty).unwrap();
        for (file, x) in [
            ("windshield.o3d", 0.0),
            ("side_window.o3d", 5.0),
            ("rear_window.o3d", 1.2),
        ] {
            add_mesh(
                t,
                file,
                Vec3::new(x - 0.5, -0.5, 1.0),
                Vec3::new(x + 0.5, 0.5, 2.0),
            );
        }
        let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
        let impact = Vec3::new(0.0, 0.0, 1.5);
        v.break_glass_for_impact(impact, 3.9, 100_000.0);
        v.break_glass_for_impact(impact, 9.0, 11_000.0);
        assert!(v.take_broken_glass().is_empty());
        v.break_glass_for_impact(impact, 8.0, 20_000.0);
        let broken = v.take_broken_glass();
        assert_eq!(broken.iter().map(|g| g.mesh).collect::<Vec<_>>(), [0]);
        assert_eq!(broken[0].glass, Glass::Laminated);
        v.break_glass_for_impact(impact, 12.0, 80_000.0);
        let broken = v.take_broken_glass();
        assert_eq!(broken.iter().map(|g| g.mesh).collect::<Vec<_>>(), [2]);
        assert_eq!(broken[0].glass, Glass::Tempered);
        assert_eq!(v.damage.panes, 2);
    }

    #[test]
    fn a_shattered_side_window_falls_out_and_scatters_its_crumbs() {
        let mut ty = bare_type();
        let t = Arc::get_mut(&mut ty).unwrap();
        add_mesh(
            t,
            "side_window.o3d",
            Vec3::new(1.2, 0.0, 1.2),
            Vec3::new(1.25, 2.0, 2.5),
        );
        let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
        v.damage.falling.push((0, 0.3, Vec3::new(1.25, 1.0, 1.8)));
        let emitters = v.particles.emitters.len();
        let lost = |m: &[BodyMark]| {
            m.iter()
                .any(|m| matches!(m, BodyMark::PaneLost { mesh: 0, point } if point.x > 1.2))
        };
        v.update_damage(0.2);
        assert!(!lost(&v.take_body_marks()));
        v.update_damage(0.2);
        assert!(lost(&v.take_body_marks()));
        assert_eq!(v.particles.emitters.len(), emitters + 1);
    }

    #[test]
    fn an_engine_hit_runs_worse_and_smokes() {
        let mut ty = bare_type();
        let t = Arc::get_mut(&mut ty).unwrap();
        t.def.damage.engine = omsi_vehicle::EnginePlace::At([0.0, -5.2, 0.8]);
        let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
        assert_eq!(v.engine_torque_factor(), 1.0);
        // a blow at the front hardly reaches the engine at the back
        v.take_hit(
            Vec3::new(0.0, 6.0, 1.0),
            -Vec3::Y,
            6.0,
            100_000.0,
            Vec3::ZERO,
        );
        assert!(v.damage.engine < 0.01, "{}", v.damage.engine);
        // one into the engine bay does
        v.take_hit(
            Vec3::new(0.0, -6.0, 0.8),
            Vec3::Y,
            10.0,
            300_000.0,
            Vec3::ZERO,
        );
        assert!(v.damage.engine > 0.3, "{}", v.damage.engine);
        let f = v.engine_torque_factor();
        assert!(f > 0.0 && f < 0.95, "{f}");
        let emitters = v.particles.emitters.len();
        v.update_damage(0.05);
        assert_eq!(
            v.particles.emitters.len(),
            emitters + 1,
            "the smoke's emitter"
        );
        let smoke = &v.particles.emitters[emitters].def;
        assert!(smoke.pos[1] < -5.5, "out of the rear: {:?}", smoke.pos);
        assert!(matches!(smoke.freq.0, PsValue::Const(f) if f > 0.0));
        // wrecked: no torque at all
        v.damage.engine = 1.0;
        assert_eq!(v.engine_torque_factor(), 0.0);
        v.repair_damage();
        assert_eq!(v.engine_torque_factor(), 1.0);
        assert_eq!(v.take_body_marks(), [BodyMark::Repaired]);
    }

    #[test]
    fn without_a_known_engine_place_there_is_no_engine_damage() {
        let mut ty = bare_type();
        Arc::get_mut(&mut ty).unwrap().def.damage.engine = omsi_vehicle::EnginePlace::Auto;
        let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
        v.take_hit(
            Vec3::new(0.0, -6.0, 0.8),
            Vec3::Y,
            10.0,
            400_000.0,
            Vec3::ZERO,
        );
        assert_eq!(v.damage.engine, 0.0);
        v.update_damage(0.05);
        assert_eq!(v.damage.smoke, None);
    }

    #[test]
    fn sliding_along_a_wall_leaves_a_long_scratch() {
        let mut ty = bare_type();
        let t = Arc::get_mut(&mut ty).unwrap();
        add_mesh(
            t,
            "body.o3d",
            Vec3::new(-1.2, -6.0, 0.3),
            Vec3::new(1.2, 6.0, 3.0),
        );
        let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
        v.physics.speed = 5.0;
        for _ in 0..20 {
            v.scrape(
                Vec3::new(1.25, 5.0, 1.0),
                -Vec3::X,
                Vec3::new(0.0, 5.0, 0.0),
            );
            v.update_damage(0.05);
        }
        for _ in 0..10 {
            v.update_damage(0.05);
        }
        let scratches: Vec<VehicleScratch> = v
            .take_body_marks()
            .into_iter()
            .filter_map(|m| match m {
                BodyMark::Scratch(s) => Some(s),
                _ => None,
            })
            .collect();
        assert!(!scratches.is_empty());
        let length: f32 = scratches
            .iter()
            .map(|s| s.scratch.from.distance(s.scratch.to))
            .sum();
        assert!(length > 3.0, "{length}");
        // back along the side from where it touched
        assert!(scratches.iter().all(|s| s.scratch.to.y < s.scratch.from.y));
        assert!(scratches.iter().all(|s| s.scratch.outward.x > 0.99));
    }

    #[test]
    fn a_small_knock_rubs_the_paint_where_it_hit() {
        let mut ty = bare_type();
        let t = Arc::get_mut(&mut ty).unwrap();
        add_mesh(
            t,
            "body.o3d",
            Vec3::new(-1.2, -6.0, 0.3),
            Vec3::new(1.2, 6.0, 3.0),
        );
        let mut v = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
        let rear = Vec3::new(0.4, -6.0, 1.0);
        for _ in 0..12 {
            v.take_hit(rear, Vec3::Y, 0.6, 2_000.0, Vec3::new(0.0, -0.6, 0.0));
        }
        let marks = v.take_body_marks();
        assert_eq!(marks.len(), 12, "a rub each and no dent");
        for m in marks {
            let BodyMark::Scratch(VehicleScratch { scratch: s, .. }) = m else {
                panic!("{m:?}");
            };
            let length = s.from.distance(s.to);
            assert!((0.19..=0.41).contains(&length), "{length}");
            assert!((s.from.lerp(s.to, 0.5) - rear).length() < 1e-3);
            assert!((s.from.y - rear.y).abs() < 1e-3, "in the panel's plane");
        }
    }

    #[test]
    fn impact_with_a_fixed_object_breaks_only_the_nearby_window() {
        let mut ty = coupling_test_type(None);
        let ty_mut = Arc::get_mut(&mut ty).unwrap();
        ty_mut.def.bounding_box = Some([2.0, 2.0, 2.0, 0.0, 0.0, 1.0]);
        ty_mut.def.rolling_resistance = 0.0;
        ty_mut.model.meshes.clear();
        ty_mut.meshes.clear();
        ty_mut.mesh_boxes.clear();
        ty_mut.mesh_bounds.clear();
        for (file, x, y) in [
            ("front_window.o3d", 0.0, 1.0),
            ("side_window.o3d", 5.0, 0.0),
        ] {
            add_mesh(
                ty_mut,
                file,
                Vec3::new(x - 0.4, y - 0.1, 1.0),
                Vec3::new(x + 0.4, y + 0.1, 2.0),
            );
        }
        let mut bus = VehicleInstance::new(ty, VehicleHost::new(Default::default()));
        bus.physics.mass_kg = 10_000.0;
        bus.dynamic_boxes.push(crate::collision::Obb::from_box(
            [1.0, 0.4, 2.0, 0.0, 0.0, 1.0],
            DVec3::new(0.0, 1.4, 0.0),
            0.0,
        ));
        bus.set_speed(10.0);

        bus.step_physics(0.1);

        let broken = bus.take_broken_glass();
        assert_eq!(broken.len(), 1, "{broken:?}");
        assert_eq!(broken[0].mesh, 0);
        assert_eq!(broken[0].energy, 500_000.0);
        assert!(broken[0].point.is_finite());
    }
}
