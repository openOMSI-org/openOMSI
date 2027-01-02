//! The panes a blow breaks: which ones, how, and how the shattered ones fall out.

use super::*;
use omsi_geometry::damage::{StruckPane, panes_near};

/// Emitters of glass crumbs a vehicle may add: every window of a long bus, both its faces.
/// One whose crumbs are gone serves again.
const CRUMBS_MAX: u32 = 40;

/// How far a pane's frame is pushed in when none of its crumbs stay (m).
const BEND_THAT_EMPTIES_A_FRAME: f32 = 0.08;

/// A shattered pane about to fall out.
#[derive(Debug, Clone, Copy)]
pub(super) struct Falling {
    pub mesh: usize,
    /// Seconds left.
    pub left: f32,
    /// Where it was hit (the mesh's frame).
    pub point: Vec3,
    /// The pane's box (the vehicle's frame).
    pub pane: Bounds,
}

/// A blow hard enough to break glass.
#[derive(Debug)]
struct Blow {
    point: Vec3,
    energy: f32,
    radius: f32,
    /// See `VehicleInstance::windows_span`.
    span: (f32, f32),
    /// The damage's count of blows, for the look of the cracks.
    seq: u32,
}

/// A mesh with glass in it that a blow reaches.
#[derive(Debug, Clone)]
struct Reached {
    mesh: usize,
    /// Where the blow lands (the mesh's frame).
    local: Vec3,
    /// Its materials that are glass (None: all of them).
    slots: Option<Vec<u32>>,
    panes: Vec<StruckPane>,
}

/// The panes of a blow being looked for on a thread: too long for a frame on a phone.
#[derive(Debug)]
pub(super) struct GlassSearch {
    blow: Blow,
    found: std::thread::JoinHandle<Vec<Reached>>,
    /// The view has drawn the frame of the blow.
    pub drawn: bool,
}

fn look_for_panes(ty: &VehicleType, near: &mut [Reached], radius: f32) {
    for r in near.iter_mut().filter(|r| !ty.mesh_dropped(r.mesh)) {
        if let Some(data) = ty.mesh_data(r.mesh) {
            r.panes = panes_near(&data, r.slots.as_deref(), r.local, radius);
        }
    }
}

/// A pane a blow reaches.
struct Struck {
    mesh: usize,
    pane: StruckPane,
    /// Its box in the vehicle's frame.
    bounds: Bounds,
    glass: Glass,
}

/// Whether two boxes are those of one pane, whichever of its sheets each was taken from.
fn same_place(a: Bounds, b: Bounds) -> bool {
    let holds = |(lo, hi): Bounds, (from, to): Bounds| {
        let middle = (from + to) * 0.5;
        middle.distance(middle.clamp(lo, hi)) < 0.1
    };
    holds(a, b) && holds(b, a)
}

impl VehicleInstance {
    /// Shattered panes fall out of their frames.
    pub(super) fn drop_shattered_panes(&mut self, dt: f32) {
        for f in &mut self.damage.falling {
            f.left -= dt;
        }
        let (fallen, falling) = std::mem::take(&mut self.damage.falling)
            .into_iter()
            .partition::<Vec<_>, _>(|f| f.left <= 0.0);
        self.damage.falling = falling;
        for Falling {
            mesh, point, pane, ..
        } in fallen
        {
            self.marks.push_back(BodyMark::PaneLost { mesh, point });
            self.drop_crumbs(pane);
        }
    }

    /// A pane that fell: its crumbs drop from all of it, on with the vehicle and a little
    /// outwards, and stay on the road for a while.
    fn drop_crumbs(&mut self, (lo, hi): Bounds) {
        let middle = (lo + hi) * 0.5;
        let (bb, size) = (self.damage_box(), hi - lo);
        let out = if size.x < size.y {
            Vec3::X * (middle.x - bb[3]).signum()
        } else {
            Vec3::Y * (middle.y - bb[4]).signum()
        };
        let throw = out * 0.6 + Vec3::new(0.0, self.physics.speed, -0.3);
        let c = PsValue::Const;
        let crumbs = ParticleSystemDef {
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
        };
        if let Some(spent) = self.particles.spent_glass() {
            *spent = crate::particles::Emitter::new(crumbs);
        } else if self.damage.crumbs < CRUMBS_MAX {
            self.damage.crumbs += 1;
            self.particles.push(crumbs);
        }
    }

    /// The crumbs set off this frame land on what is under them: the plane the wheels stand
    /// on runs under a pavement.
    pub(in crate::vehicle) fn find_crumbs_ground(&self, set: &mut crate::particles::ParticleSet) {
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
    pub(in crate::vehicle) fn is_glass(&self, i: usize) -> bool {
        self.glass_of(i, None).is_some()
    }

    /// How mesh `i` breaks, if it is glass: as the file's `[damage_glass]` says, else a
    /// windscreen (by its name, or a pane facing forward at the front) is laminated and any
    /// other pane tempered. With `pane` (its box, the vehicle's frame) that pane decides, of
    /// a mesh that is not all glass too: all the windows of a bus may be one mesh.
    pub(super) fn glass_of(&self, i: usize, pane: Option<Bounds>) -> Option<Glass> {
        let mesh = self.ty.meshes.get(i)?;
        let names = mesh_names(&self.ty, i);
        match self.ty.def.damage.glass_kind(&names_of(&names)) {
            GlassKind::None => return None,
            GlassKind::Laminated => return Some(Glass::Laminated),
            GlassKind::Tempered => return Some(Glass::Tempered),
            GlassKind::Auto => {}
        }
        if pane.is_none() && !is_glass_mesh(&self.ty, mesh) {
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
        let faces_ahead = |(lo, hi): Bounds| {
            let size = hi - lo;
            let mid = (lo + hi) * 0.5;
            mid.y > bb[4] + bb[1] * 0.35 && size.y < size.x * 0.6 && size.x > 0.8
        };
        let windscreen =
            posed_box(self, i).is_some_and(faces_ahead) || pane.is_some_and(faces_ahead);
        Some(if windscreen {
            Glass::Laminated
        } else {
            Glass::Tempered
        })
    }

    /// Where the vehicle's windows end behind and in front (a car's are not where its body
    /// ends).
    fn windows_span(&self) -> (f32, f32) {
        // (whether it is glass last: that goes through its names, too slow for every mesh)
        let (mut rear, mut front) = (f32::MAX, f32::MIN);
        for i in 0..self.ty.meshes.len() {
            let Some((lo, hi)) = posed_box(self, i) else {
                continue;
            };
            if hi.z - lo.z >= 0.35 && (lo.y < rear || hi.y > front) && self.is_glass(i) {
                (rear, front) = (rear.min(lo.y), front.max(hi.y));
            }
        }
        if rear <= front {
            return (rear, front);
        }
        let bb = self.damage_box();
        (bb[4] - bb[1] * 0.5, bb[4] + bb[1] * 0.5)
    }

    /// Whether a pane is a window in the vehicle's outside, not a partition inside it.
    fn is_outside(&self, (lo, hi): Bounds, (rear, front): (f32, f32)) -> bool {
        let bb = self.damage_box();
        let (size, mid) = (hi - lo, (lo + hi) * 0.5);
        let half = Vec3::new(bb[0], bb[1], bb[2]) * 0.5;
        let beside = size.x < 0.35 && (mid.x - bb[3]).abs() > half.x - 0.35;
        let door_swung_out = hi.x > bb[3] + half.x + 0.1 || lo.x < bb[3] - half.x - 0.1;
        let above = size.z < 0.35 && mid.z > bb[5] + half.z - 0.35;
        let at_an_end = size.y < size.x * 2.0 && (hi.y > front - 0.6 || lo.y < rear + 0.6);
        beside || door_swung_out || above || at_an_end
    }

    /// Mesh `i`, if a blow reaches it and there is glass in it.
    fn reached(&self, i: usize, point: Vec3, radius: f32) -> Option<Reached> {
        let (lo, hi) = posed_box(self, i)?;
        if point.distance(point.clamp(lo, hi)) > radius {
            return None;
        }
        let slots = self.ty.glass_slots(i);
        (slots.is_some() || self.is_glass(i)).then(|| Reached {
            mesh: i,
            local: self.mesh_transforms[i].inverse().transform_point3(point),
            slots,
            panes: Vec::new(),
        })
    }

    /// The panes of a mesh a blow reaches.
    fn panes_struck(&self, reached: Reached, blow: &Blow) -> Vec<Struck> {
        let i = reached.mesh;
        let struck = |pane, bounds, glass| Struck {
            mesh: i,
            pane,
            bounds,
            glass,
        };
        let (Some((lo, hi)), Some(transform)) = (posed_box(self, i), self.mesh_transforms.get(i))
        else {
            return Vec::new();
        };
        let named = self.glass_of(i, None);
        let names = mesh_names(&self.ty, i);
        let asked = self.ty.def.damage.glass_kind(&names_of(&names)) != GlassKind::Auto;
        // (an AI vehicle's dropped mesh: a crash does not wait for its file, so of all its
        // windows only the place that was hit is known)
        if self.ty.mesh_dropped(i) {
            // (all its windows may be one mesh, as wide and long as the body)
            let all_round = hi.x - lo.x > self.damage_box()[0] * 0.7 && hi.y - lo.y > 1.5;
            if !(asked || all_round || self.is_outside((lo, hi), blow.span)) {
                return Vec::new();
            }
            let nearest = blow.point.clamp(lo, hi);
            let around = ((nearest - 0.5).max(lo), (nearest + 0.5).min(hi));
            let pane = StruckPane {
                point: reached.local,
                bounds: moved(&transform.inverse(), around),
            };
            return (named.into_iter())
                .map(|glass| struck(pane, around, glass))
                .collect();
        }
        (reached.panes.into_iter())
            .filter_map(|pane| {
                let bounds = moved(transform, pane.bounds);
                // (of a mesh that is not named glass, no small pane: it may cover a gauge)
                let size = (bounds.1 - bounds.0).to_array();
                let small = size.iter().filter(|s| **s >= 0.35).count() < 2;
                if (named.is_none() && small) || !(asked || self.is_outside(bounds, blow.span)) {
                    return None;
                }
                Some(struck(pane, bounds, self.glass_of(i, Some(bounds))?))
            })
            .collect()
    }

    pub(super) fn break_glass_for_impact(&mut self, point: Vec3, speed: f32, energy: f32) {
        if !self.damage_on() || !breaks_glass(speed, energy) {
            return;
        }
        // (a body pressed along a wall is hit in the same place frame after frame)
        let again = |(at, e): (Vec3, f32)| at.distance(point) < 0.3 && energy <= e;
        if self.damage.glass_blow.is_some_and(again) {
            return;
        }
        self.damage.glass_blow = Some((point, energy));
        let radius = (0.45 + (energy / 100_000.0).sqrt() * 0.45).clamp(0.6, 1.5);
        let blow = Blow {
            point,
            energy,
            radius,
            span: self.windows_span(),
            seq: self.damage.seq,
        };
        let mut near: Vec<Reached> = (0..self.ty.meshes.len())
            .filter_map(|i| self.reached(i, point, radius))
            .collect();
        if near.iter().all(|r| self.ty.mesh_dropped(r.mesh)) {
            return self.break_panes(&blow, near);
        }
        let (ty, mut sought) = (self.ty.clone(), near.clone());
        let search = std::thread::Builder::new()
            .name("broken glass".into())
            .spawn(move || {
                look_for_panes(&ty, &mut sought, radius);
                sought
            });
        match search {
            Ok(found) => self.damage.searches.push(GlassSearch {
                blow,
                found,
                drawn: false,
            }),
            Err(_) => {
                look_for_panes(&self.ty, &mut near, radius);
                self.break_panes(&blow, near);
            }
        }
    }

    /// The panes found since the last frame break. Always in the frame after the blow's (one
    /// may take several steps), so that a drive plays back alike.
    pub(super) fn break_found_panes(&mut self) {
        for search in std::mem::take(&mut self.damage.searches) {
            if search.drawn {
                let near = search.found.join().unwrap_or_default();
                self.break_panes(&search.blow, near);
            } else {
                self.damage.searches.push(search);
            }
        }
    }

    fn break_panes(&mut self, blow: &Blow, near: Vec<Reached>) {
        let &Blow {
            point,
            energy,
            radius,
            seq,
            ..
        } = blow;
        let struck: Vec<Struck> = (near.into_iter())
            .flat_map(|r| self.panes_struck(r, blow))
            .collect();
        // (a pane's inner and outer faces are often two meshes: they break alike, and fall
        // together or stay)
        let mut panes: Vec<(Vec3, u32, Option<f32>)> = Vec::new();
        let away = |(lo, hi): Bounds| point.distance(point.clamp(lo, hi));
        let nearest = (struck.iter().map(|s| away(s.bounds))).fold(f32::MAX, f32::min);
        let dent = self.dent_size(energy);
        let bent = |b: Bounds| {
            dent.is_some_and(|(depth, reach)| {
                depth * (1.0 - away(b) / reach).max(0.0).powi(2) > BEND_THAT_EMPTIES_A_FRAME
            })
        };
        for s in struck {
            // (an AI vehicle's pane has no known edges: another blow this near is on it too)
            let dropped = self.ty.mesh_dropped(s.mesh);
            let near = |a: Bounds, b: Bounds| (a.0 + a.1).distance(b.0 + b.1) * 0.5 < 1.2;
            let known = |b: &(usize, Bounds)| {
                let (a, b) = ((b.0, b.1), (s.mesh, s.pane.bounds));
                a.0 == b.0 && (same_place(a.1, b.1) || dropped && near(a.1, b.1))
            };
            if self.damage.broken.iter().any(known) {
                continue;
            }
            self.damage.broken.push((s.mesh, s.pane.bounds));
            self.damage.panes += 1;
            self.damage.crack = Some((point, energy));
            let middle = (s.bounds.0 + s.bounds.1) * 0.5;
            let same = panes.iter().find(|p| p.0.distance(middle) < 0.15);
            let (_, seed, falls) = same.copied().unwrap_or_else(|| {
                let falls = self.damage.rand() < 0.7 || bent(s.bounds);
                let delay = 0.25 + 0.9 * self.damage.rand();
                let seed = (panes.len() as u32 + 1).wrapping_mul(0x9e37_79b9) ^ seq;
                panes.push((middle, seed, falls.then_some(delay)));
                panes[panes.len() - 1]
            });
            let further = ((away(s.bounds) - nearest) / radius).min(1.0);
            self.broken_glass.push_back(BrokenGlass {
                mesh: s.mesh,
                point: s.pane.point,
                energy: energy * (1.0 - 0.5 * further),
                glass: s.glass,
                seed,
            });
            if let (Glass::Tempered, Some(left)) = (s.glass, falls) {
                self.damage.falling.push(Falling {
                    mesh: s.mesh,
                    left,
                    point: s.pane.point,
                    pane: s.bounds,
                });
            }
        }
    }

    /// Glass of the vehicle that broke since the last call: where in the world, and the
    /// energy of the blow (J).
    pub fn take_glass_crack(&mut self) -> Option<(DVec3, f32)> {
        let front = (self.damage.crack.take())
            .map(|(at, energy)| (self.position, self.world_transform(), at, energy));
        let parts = self.trailers.iter_mut().filter_map(|t| {
            let (at, energy) = t.damage.crack.take()?;
            Some((t.position, t.world_transform(), at, energy))
        });
        (front.into_iter().chain(parts))
            .map(|(origin, m, at, energy)| (origin + m.transform_vector3(at).as_dvec3(), energy))
            .max_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Take the glass panes broken by an accident for per-instance visual shattering.
    pub fn take_broken_glass(&mut self) -> Vec<BrokenGlass> {
        self.damage.frame_drawn();
        self.break_found_panes();
        std::mem::take(&mut self.broken_glass).into()
    }
}

impl VehicleType {
    /// The material slots of mesh `i` that are its glass, where the others are its frame or
    /// the body round it (a door); None for a mesh all of one kind, or whose glass never
    /// breaks (an AI vehicle's, or `[damage_glass]` says so).
    pub fn glass_slots(&self, i: usize) -> Option<Vec<u32>> {
        let materials = &self.meshes.get(i)?.materials;
        let kind = (self.def.damage).glass_kind(&names_of(&mesh_names(self, i)));
        if kind == GlassKind::None || self.mesh_dropped(i) {
            return None;
        }
        let slots: Vec<u32> = (0u32..)
            .zip(materials)
            .filter(|(_, m)| is_pane_texture(&m.texture))
            .map(|(k, _)| k)
            .collect();
        (!slots.is_empty() && slots.len() < materials.len()).then_some(slots)
    }
}

/// Whether a texture is a pane's, not that of its frame.
fn is_pane_texture(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let frame = ["rahmen", "frame", "gummi", "dichtung"];
    looks_like_glass(&name) && !frame.iter().any(|w| name.contains(w))
}

fn looks_like_glass(text: &str) -> bool {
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
}

pub(super) fn is_glass_mesh(ty: &VehicleType, mesh: &VehicleMesh) -> bool {
    let Some(def) = ty.model.meshes.get(mesh.def_index) else {
        return false;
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
        return mesh.materials.len() > 1
            && mesh.materials.iter().all(|m| is_pane_texture(&m.texture));
    }
    mesh.materials.iter().any(|m| looks_like_glass(&m.texture))
        || def.materials.iter().any(|m| looks_like_glass(&m.texture))
}
