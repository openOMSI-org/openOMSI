//! A vehicle's wiper blades and the field each has swept (openOMSI): the player's glass
//! clears its rain where they pass (`omsi_scene::window_wipers`), and every vehicle's road
//! dirt is wiped off the glass they have swept (#1386, `WiperSweep`, the picture's
//! `road_dirt`).

use super::VehicleType;
use glam::{Mat4, Vec3};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

/// Meshes of one wiper lie at most this far apart (m).
const TOUCHING: f32 = 0.15;
/// Of two meshes of one wiper that turn alike, one under this share of the other's length is
/// its arm.
const CLEARLY_SHORTER: f32 = 0.8;

/// A wiper blade: its mesh and the two ends of its rubber, in the mesh's own frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Blade {
    pub mesh: usize,
    pub ends: [Vec3; 2],
}

/// The wiper blades of `ty`: the meshes a wiper variable turns, named as a wiper (not its
/// switch, its motor or the washer), a separate blade before an arm the blade is not part
/// of; where no mesh is named so, the ones that move as a blade does (`moved_blades`).
/// Found once per type (a file read anew may have other meshes).
pub fn blades(ty: &VehicleType) -> Arc<Vec<Blade>> {
    type Found = HashMap<(PathBuf, usize), Arc<Vec<Blade>>>;
    static CACHE: std::sync::OnceLock<parking_lot::Mutex<Found>> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| parking_lot::Mutex::new(HashMap::new()));
    let key = (ty.def.path.clone(), ty.meshes.len());
    if let Some(b) = cache.lock().get(&key) {
        return b.clone();
    }
    let found = Arc::new(find_blades(ty));
    cache.lock().insert(key, found.clone());
    found
}

fn find_blades(ty: &VehicleType) -> Vec<Blade> {
    let named = keep_blades(ty, named_blades(ty));
    if named.is_empty() {
        keep_blades(ty, moved_blades(ty))
    } else {
        named
    }
}

/// The meshes named as a wiper that a wiper variable turns.
fn named_blades(ty: &VehicleType) -> Vec<Blade> {
    let mut found = Vec::new();
    for (mesh, vm) in ty.meshes.iter().enumerate() {
        let Some(def) = ty.model.meshes.get(vm.def_index) else {
            continue;
        };
        let name = def.file.to_ascii_lowercase();
        let animated = def.animations.iter().any(|a| {
            let v = a.variable.to_ascii_lowercase();
            v.contains("wiper") || v.contains("wisch")
        });
        // Prefer a separate blade; some buses (C2) export blade and arm together.
        if !animated
            || !["wiper", "wisch"].iter().any(|s| name.contains(s))
            || ["wash", "wasser", "schalter", "switch", "hebel", "motor"]
                .iter()
                .any(|s| name.contains(s))
        {
            continue;
        }
        // A separate blade takes precedence over an arm mesh.
        if name.contains("arm")
            && ty.model.meshes.iter().any(|d| {
                let n = d.file.to_ascii_lowercase();
                n.contains("wischerblatt") || n.contains("wiperblade") || n.contains("wiper_blade")
            })
        {
            continue;
        }
        found.extend(blade_of(ty, mesh));
    }
    found
}

/// The blades of a bus whose meshes are named in another language (`wycieraczkaL.o3d`,
/// `Dvorn_schet_R.o3d`, #4924), told by what moves them: OMSI's `wiperpos…` variables turn
/// the blades, their arms and the washer's water. The water shows only while washing, and a
/// blade carried by arms turns with them and against them, so it has more turns than they,
/// or is the longer where they turn alike. Only what lies on each other is compared: the two
/// wipers of a bus may be built each their own way (the Citelis).
fn moved_blades(ty: &VehicleType) -> Vec<Blade> {
    let mut found: Vec<(Blade, usize, f32)> = Vec::new();
    for (mesh, vm) in ty.meshes.iter().enumerate() {
        let Some(def) = ty.model.meshes.get(vm.def_index) else {
            continue;
        };
        let turns = def
            .animations
            .iter()
            .filter(|a| {
                a.variable
                    .trim()
                    .to_ascii_lowercase()
                    .starts_with("wiperpos")
            })
            .count();
        let water = def
            .visible_any
            .iter()
            .flatten()
            .any(|c| c.variable.to_ascii_lowercase().contains("wash"));
        if turns == 0 || water {
            continue;
        }
        if let Some(blade) = blade_of(ty, mesh) {
            found.push((blade, turns, blade.ends[0].distance(blade.ends[1])));
        }
    }
    // (a spoiler or a joint that moves with the blade is far shorter)
    let longest = found.iter().map(|f| f.2).fold(0.0, f32::max);
    found.retain(|f| f.2 > longest * 0.5);
    let placed = |b: &Blade| b.ends.map(|e| ty.meshes[b.mesh].pivot.transform_point3(e));
    let is_arm = |(arm, turns, length): &(Blade, usize, f32)| {
        found.iter().any(|(blade, more, longer)| {
            (more > turns || (more == turns && *length < longer * CLEARLY_SHORTER))
                && segment_distance(placed(arm), placed(blade)) < TOUCHING
        })
    };
    found.iter().filter(|f| !is_arm(f)).map(|f| f.0).collect()
}

/// The shortest distance between two segments.
fn segment_distance([a, b]: [Vec3; 2], [c, d]: [Vec3; 2]) -> f32 {
    let to = |p: Vec3, [a, b]: [Vec3; 2]| {
        let t = (p - a).dot(b - a) / a.distance_squared(b).max(1e-12);
        p.distance(a.lerp(b, t.clamp(0.0, 1.0)))
    };
    let ends = to(a, [c, d])
        .min(to(b, [c, d]))
        .min(to(c, [a, b]))
        .min(to(d, [a, b]));
    // (nearest away from all four ends: where their lines pass each other)
    let (u, v, w) = (b - a, d - c, c - a);
    let n = u.cross(v);
    let n2 = n.length_squared();
    let (s, t) = (w.cross(v).dot(n) / n2, w.cross(u).dot(n) / n2);
    if n2 > 1e-12 && (0.0..=1.0).contains(&s) && (0.0..=1.0).contains(&t) {
        return ends.min(w.dot(n).abs() / n2.sqrt());
    }
    ends
}

/// `mesh` as a blade. An AI type keeps no vertices: this reads the mesh from its file.
fn blade_of(ty: &VehicleType, mesh: usize) -> Option<Blade> {
    let ends = rubber_ends(&ty.mesh_data(mesh)?.positions)?;
    Some(Blade { mesh, ends })
}

/// The two ends of the narrow rubber strip, whatever the mesh is named: a plain principal
/// axis tilts towards the arm of a combined mesh and clears the glass at that wrong angle.
/// The axis is kept as a fallback for a mesh made only of rubber.
fn rubber_ends(points: &[Vec3]) -> Option<[Vec3; 2]> {
    combined_blade_ends(points).or_else(|| blade_ends(points))
}

/// The blades among `found`, each once.
fn keep_blades(ty: &VehicleType, found: Vec<Blade>) -> Vec<Blade> {
    let mut blades = Vec::new();
    // The same ends in vehicle space, parallel to `blades` (their `ends` are mesh-local),
    // and the model mesh each kept blade came from.
    let mut placed: Vec<[Vec3; 2]> = Vec::new();
    let mut kept_defs: Vec<usize> = Vec::new();
    let mut kept_pivots: Vec<Mat4> = Vec::new();
    let mut kept_chains: Vec<Vec<usize>> = Vec::new();
    // The defs in mesh order, for resolving `[animparent]` chains as `link_parents` does.
    let defs: Vec<Option<&omsi_model::MeshDef>> = ty
        .meshes
        .iter()
        .map(|m| ty.model.meshes.get(m.def_index))
        .collect();
    let linked = !omsi_cfg::flags::OMSI_NO_ANIMPARENT.is_set();
    for Blade { mesh, ends } in found {
        let vm = &ty.meshes[mesh];
        let Some(def) = ty.model.meshes.get(vm.def_index) else {
            continue;
        };
        // The same rubber exported twice (a far LOD of the blade mesh, a blade listed under
        // two names) is one blade: every consumer tracks and wipes with each entry, so a
        // duplicate paid for itself at every step for nothing. Coincidence is judged on the
        // ends placed in vehicle space by each mesh's pivot: the same `.o3d` reused for the
        // left and right wipers has identical mesh-local ends but different pivots, and
        // those are two blades, not one. Copies a script switches or moves independently
        // are separate blades too: consumers skip a hidden mesh's blade, so only copies
        // with the same `[visible]` conditions, animations, pivot and resolved
        // `[animparent]` chain are one blade.
        let here = ends.map(|e| vm.pivot.transform_point3(e));
        let chain = parent_chain(&defs, mesh, linked);
        let duplicate = placed
            .iter()
            .zip(&kept_defs)
            .zip(&kept_pivots)
            .zip(&kept_chains)
            .any(|(((b, &kept_def), &kept_pivot), kept_chain)| {
                let kept = &ty.model.meshes[kept_def];
                kept.visible_any == def.visible_any
                    && kept.animations == def.animations
                    && kept_pivot == vm.pivot
                    && kept_chain == &chain
                    && ((b[0].distance_squared(here[0]) < 0.02 * 0.02
                        && b[1].distance_squared(here[1]) < 0.02 * 0.02)
                        || (b[0].distance_squared(here[1]) < 0.02 * 0.02
                            && b[1].distance_squared(here[0]) < 0.02 * 0.02))
            });
        if !duplicate {
            blades.push(Blade { mesh, ends });
            placed.push(here);
            kept_defs.push(vm.def_index);
            kept_pivots.push(vm.pivot);
            kept_chains.push(chain);
        }
    }
    blades
}

/// The mesh `[animparent]` resolution (`anim::link_parents`) picks as `i`'s parent:
/// the last mesh before it carrying the named `[mesh_ident]`, else the first anywhere.
fn resolved_parent(defs: &[Option<&omsi_model::MeshDef>], i: usize) -> Option<usize> {
    let name = defs.get(i)?.as_ref()?.anim_parent.as_deref()?.trim();
    if name.is_empty() {
        return None;
    }
    let named = |d: &Option<&omsi_model::MeshDef>| {
        d.as_ref()
            .and_then(|d| d.mesh_ident.as_deref())
            .is_some_and(|m| m.trim().eq_ignore_ascii_case(name))
    };
    defs[..i]
        .iter()
        .rposition(|d| named(d))
        .or_else(|| defs.iter().position(|d| named(d)))
        .filter(|&p| p != i)
}

/// `i`'s resolved parent chain, nearest first, cut where a loop closes.
fn parent_chain(defs: &[Option<&omsi_model::MeshDef>], i: usize, linked: bool) -> Vec<usize> {
    let mut chain = Vec::new();
    if !linked {
        return chain;
    }
    let mut cur = i;
    while let Some(p) = resolved_parent(defs, cur) {
        if p == cur || chain.contains(&p) {
            break;
        }
        chain.push(p);
        cur = p;
    }
    chain
}

/// An arm biases the principal axis of a combined mesh away from the rubber. Find
/// its dominant long, narrow strip first, using a bounded set of candidate lines.
/// This runs once on loading; both density and length favour the blade over its joints.
pub fn combined_blade_ends(points: &[Vec3]) -> Option<[Vec3; 2]> {
    if points.len() < 2 {
        return None;
    }
    let mut best = None;
    let mut score = 0.0;
    for i in 0..64 {
        let a = points[i * points.len() / 64];
        // A fixed stride samples across exporter vertex groups without a runtime RNG.
        let b = points[(i * 811 + points.len() / 2) % points.len()];
        if a.distance_squared(b) < 0.09 {
            continue;
        }
        let axis = (b - a).normalize();
        let mut count = 0;
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for &p in points {
            let d = p - a;
            if d.cross(axis).length_squared() < 0.015 * 0.015 {
                count += 1;
                let t = d.dot(axis);
                lo = lo.min(t);
                hi = hi.max(t);
            }
        }
        let candidate = count as f32 * (hi - lo).powi(2);
        if candidate > score {
            score = candidate;
            best = Some((a, axis));
        }
    }
    let (a, axis) = best?;
    let contact: Vec<_> = points
        .iter()
        .copied()
        .filter(|p| (*p - a).cross(axis).length_squared() < 0.015 * 0.015)
        .collect();
    blade_ends(&contact)
}

/// Principal axis of the narrow blade mesh; box diagonals include its thickness and
/// give the wrong contact line on a blade exported at an angle.
pub fn blade_ends(points: &[Vec3]) -> Option<[Vec3; 2]> {
    if points.len() < 2 {
        return None;
    }
    let centre = points.iter().copied().sum::<Vec3>() / points.len() as f32;
    let mut axis = points
        .iter()
        .map(|p| *p - centre)
        .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))?
        .normalize_or_zero();
    for _ in 0..8 {
        axis = points
            .iter()
            .map(|p| {
                let d = *p - centre;
                d * d.dot(axis)
            })
            .sum::<Vec3>()
            .normalize_or_zero();
    }
    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
    for p in points {
        let t = (*p - centre).dot(axis);
        lo = lo.min(t);
        hi = hi.max(t);
    }
    (hi - lo > 0.15 && hi - lo < 2.0).then_some([centre + axis * lo, centre + axis * hi])
}

impl super::VehicleInstance {
    /// Where the wiper blades are now, onto their fields (`WiperSweep::track`): while the
    /// picture lays the road dirt on vehicles and once this one has any on it.
    pub(super) fn track_wipers(&mut self, dt: f32) {
        if !super::road_dirt::procedural_dirt() || self.ty.def.procedural_dirt_off {
            return;
        }
        if self.wiper_sweeps.is_empty() && self.road_dirt.clean() {
            return;
        }
        let blades = self
            .wiper_blades
            .get_or_insert_with(|| blades(&self.ty))
            .clone();
        if self.wiper_sweeps.len() != blades.len() {
            self.wiper_sweeps = vec![WiperSweep::default(); blades.len()];
        }
        let liquid = self.host.precip_type != 2.0 || self.host.temperature > 0.0;
        let wet = (liquid && self.host.falling_precip() > 0.0)
            || self.road_dirt.wet > 0.3
            || self.var("wiper_wash").is_some_and(|w| w > 0.0);
        let settle = super::RoadDirt::settle_rate_with(
            self.dirt_weather(),
            self.road_dirt_rate(),
            self.traffic_front_dirt_rate,
        );
        for (b, s) in blades.iter().zip(self.wiper_sweeps.iter_mut()) {
            let Some(m) = self.mesh_transforms.get(b.mesh) else {
                continue;
            };
            s.track(b.ends.map(|p| m.transform_point3(p)), dt, wet, settle);
        }
    }
}

/// How many places along a blade's travel its field is kept at.
pub const SWEEP_SAMPLES: usize = 10;
/// How far apart (m, the blade's middle) the first places are kept; when they run out the
/// spacing doubles and every other one goes.
const FIRST_SPACING: f32 = 0.05;
/// A blade whose middle moved less than this in a frame (m) stands still.
const MOVING: f32 = 1e-3;

/// The field a wiper blade has swept on the glass and how much of the road dirt it has
/// wiped off it. The field is learnt from the blade itself as it moves, whatever kind of
/// wiper it is (one turning about its arm's pivot, a pantograph one that stays upright):
/// the blade at places along its travel, in order from one end of it to the other, the
/// glass between two of them swept.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WiperSweep {
    /// The blade's two ends at each place (model frame), the first `count` of them.
    pub places: [[Vec3; 2]; SWEEP_SAMPLES],
    pub count: usize,
    /// How much of the road dirt is wiped off the field, 0..1: the blade clears what it
    /// passes over at once (most of it dry, all of it on wet glass), and the dirt the
    /// wheels throw up settles on the field again as it does on the rest of the glass.
    pub clear: f32,
    spacing: f32,
    last: Vec3,
    /// The segment `learn` last saw: a parked blade presents the very same ends every step,
    /// and re-learning them only re-walked the kept places to rediscover that.
    learned: Option<[Vec3; 2]>,
}

impl Default for WiperSweep {
    fn default() -> Self {
        Self {
            places: [[Vec3::ZERO; 2]; SWEEP_SAMPLES],
            count: 0,
            clear: 0.0,
            spacing: FIRST_SPACING,
            last: Vec3::ZERO,
            learned: None,
        }
    }
}

fn middle(s: &[Vec3; 2]) -> Vec3 {
    (s[0] + s[1]) * 0.5
}

impl WiperSweep {
    /// The places, in order along the travel.
    pub fn places(&self) -> &[[Vec3; 2]] {
        &self.places[..self.count]
    }

    /// Whether the blade has swept any glass yet.
    pub fn swept(&self) -> bool {
        self.count >= 2
    }

    /// One frame of `dt` s: the blade is at `now` (its ends, model frame), the glass is
    /// `wet` (rain, the washer), and the road dirt settles at `settle` per second on clean
    /// glass (`RoadDirt::settle_rate`).
    pub fn track(&mut self, now: [Vec3; 2], dt: f32, wet: bool, settle: f32) {
        if !now.iter().all(|p| p.is_finite()) {
            return;
        }
        let mid = middle(&now);
        let moving = self.count > 0 && mid.distance(self.last) > MOVING;
        self.last = mid;
        if self.learned != Some(now) {
            self.learned = Some(now);
            self.learn(now);
        }
        if dt > 0.0 && settle.is_finite() {
            self.clear *= (-dt * settle.max(0.0)).exp();
        }
        if moving && self.swept() && dt > 0.0 {
            // (a dry blade leaves a smear of what it pushed aside)
            let target = if wet { 1.0 } else { 0.8 };
            if self.clear < target {
                self.clear += (target - self.clear) * (1.0 - (-dt / 0.4).exp());
            }
        }
        self.clear = self.clear.clamp(0.0, 1.0);
    }

    /// Keep `now` as a place of the field if it lies beyond the spacing from every kept one.
    fn learn(&mut self, now: [Vec3; 2]) {
        let mid = middle(&now);
        if self.count == 0 {
            self.places[0] = now;
            self.count = 1;
            return;
        }
        // In order along the travel: the distance from the first place grows along it (an
        // arc of under half a turn). Beyond the last place, or the first: a new end - one
        // nearer than the spacing moves that end out instead (the field reached the whole
        // travel only to within the spacing of its ends).
        let first = middle(&self.places[0]);
        let last = middle(&self.places[self.count - 1]);
        let span = first.distance(last);
        let near = |p: Vec3| p.distance(mid) < self.spacing;
        let end = if self.count < 2 {
            None
        } else if mid.distance(first) > span {
            Some(self.count - 1)
        } else if mid.distance(last) > span {
            Some(0)
        } else {
            None
        };
        if let Some(k) = end
            && near(middle(&self.places[k]))
        {
            self.places[k] = now;
            return;
        }
        if self.places().iter().any(|s| near(middle(s))) {
            return;
        }
        if self.count == SWEEP_SAMPLES {
            self.thin();
        }
        let at = match end {
            Some(0) => 0,
            Some(_) => self.count,
            None => {
                let d = mid.distance(first);
                (1..self.count)
                    .find(|&k| middle(&self.places[k]).distance(first) > d)
                    .unwrap_or(self.count)
            }
        };
        self.places.copy_within(at..self.count, at + 1);
        self.places[at] = now;
        self.count += 1;
    }

    /// Every other place, the two ends kept, at twice the spacing.
    fn thin(&mut self) {
        let n = self.count;
        let mut kept = 0;
        for k in 0..n {
            if k % 2 == 0 || k == n - 1 {
                self.places[kept] = self.places[k];
                kept += 1;
            }
        }
        self.count = kept;
        self.spacing *= 2.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A blade 0.8 m long on an arm turning about (x0, 1.0) in the x-z plane at y 5.
    fn pendulum(x0: f32, angle: f32) -> [Vec3; 2] {
        let dir = Vec3::new(angle.sin(), 0.0, angle.cos());
        let pivot = Vec3::new(x0, 5.0, 1.0);
        [pivot + dir * 0.15, pivot + dir * 0.95]
    }

    #[test]
    fn the_field_is_learnt_in_order_along_the_travel() {
        let mut s = WiperSweep::default();
        // parked at one end, then sweeping across and back twice
        for k in 0..400 {
            let t = k as f32 * 0.02;
            let a = -1.2 + 2.4 * (0.5 - 0.5 * (t * 2.0).cos());
            s.track(pendulum(0.0, a), 0.02, true, 0.0);
        }
        assert!(s.count >= 6 && s.count <= SWEEP_SAMPLES, "{}", s.count);
        // the places run from one end of the travel to the other
        let first = middle(&s.places[0]);
        for w in s.places().windows(2) {
            assert!(middle(&w[1]).distance(first) > middle(&w[0]).distance(first));
        }
        let ends = [middle(&s.places[0]), middle(&s.places[s.count - 1])];
        let want = [middle(&pendulum(0.0, -1.2)), middle(&pendulum(0.0, 1.2))];
        assert!(
            (ends[0].distance(want[0]) < 0.05 && ends[1].distance(want[1]) < 0.05)
                || (ends[0].distance(want[1]) < 0.05 && ends[1].distance(want[0]) < 0.05),
            "{ends:?}"
        );
        assert!(s.clear > 0.95, "{}", s.clear);
    }

    #[test]
    fn a_parked_blade_wipes_nothing_and_the_dirt_settles_again() {
        let mut s = WiperSweep::default();
        for _ in 0..100 {
            s.track(pendulum(0.0, -1.2), 0.02, true, 0.0);
        }
        assert!(!s.swept() && s.clear == 0.0);
        for k in 0..100 {
            s.track(pendulum(0.0, -1.2 + k as f32 * 0.024), 0.02, false, 0.0);
        }
        assert!(s.swept() && (s.clear - 0.8).abs() < 0.05, "{}", s.clear);
        // parked again, driving on a wet road: the field soils over again
        for _ in 0..600 {
            s.track(pendulum(0.0, 1.2), 1.0, false, 1.0 / 600.0);
        }
        assert!(s.clear < 0.35, "{}", s.clear);
    }

    /// A bus of straight strips: each mesh's file, the variables that turn it, its length
    /// (m) and the variable it is shown by.
    fn bus(meshes: &[(&str, &[&str], f32, Option<&str>)]) -> VehicleType {
        let mut ty = VehicleType {
            def: Default::default(),
            model: Default::default(),
            model_dir: PathBuf::new(),
            program: Default::default(),
            meshes: Vec::new(),
            lod_meshes: Vec::new(),
            paint_schemes: Vec::new(),
            texchanges: Vec::new(),
            wheel_meshes: Vec::new(),
            suspension_axles: Vec::new(),
            missing_packs: Vec::new(),
            mesh_bounds: Vec::new(),
            mesh_boxes: Vec::new(),
        };
        for (i, (file, turned_by, length, shown_by)) in meshes.iter().enumerate() {
            let strip = |k: i32| Vec3::new(i as f32, 5.0, 1.0 + length * k as f32 / 20.0);
            ty.model.meshes.push(omsi_model::MeshDef {
                file: file.to_string(),
                animations: turned_by
                    .iter()
                    .map(|v| omsi_model::Animation {
                        variable: v.to_string(),
                        ..Default::default()
                    })
                    .collect(),
                visible_any: shown_by
                    .iter()
                    .map(|v| {
                        vec![omsi_model::VisibleCond {
                            variable: v.to_string(),
                            ..Default::default()
                        }]
                    })
                    .collect(),
                ..Default::default()
            });
            ty.meshes.push(crate::vehicle::VehicleMesh {
                def_index: i,
                data: omsi_geometry::MeshData {
                    positions: (0..=20).map(strip).collect(),
                    ..Default::default()
                },
                file: PathBuf::new(),
                stamp: 0,
                materials: Vec::new(),
                overrides: Vec::new(),
                pivot: Mat4::IDENTITY,
                viewpoint: 0,
                skin: Vec::new(),
                keep_winding: false,
            });
        }
        ty
    }

    fn found(meshes: &[(&str, &[&str], f32, Option<&str>)]) -> Vec<usize> {
        find_blades(&bus(meshes)).iter().map(|b| b.mesh).collect()
    }

    /// `found`, each mesh moved to its place (m) by its pivot.
    fn found_at(meshes: &[(&str, &[&str], f32, Option<&str>)], places: &[Vec3]) -> Vec<usize> {
        let mut ty = bus(meshes);
        for (i, (vm, place)) in ty.meshes.iter_mut().zip(places).enumerate() {
            vm.pivot = Mat4::from_translation(*place - Vec3::new(i as f32, 5.0, 1.0));
        }
        find_blades(&ty).iter().map(|b| b.mesh).collect()
    }

    #[test]
    fn the_shortest_distance_of_two_segments() {
        let x = [Vec3::ZERO, Vec3::X];
        let cases = [
            // crossing over the middle, beside an end, parallel, in one line
            ([Vec3::new(0.5, -1.0, 0.1), Vec3::new(0.5, 1.0, 0.1)], 0.1),
            ([Vec3::new(1.3, -1.0, 0.0), Vec3::new(1.3, 1.0, 0.0)], 0.3),
            ([Vec3::new(0.2, 0.2, 0.0), Vec3::new(3.0, 0.2, 0.0)], 0.2),
            ([Vec3::new(1.5, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0)], 0.5),
        ];
        for (other, want) in cases {
            assert!(
                (segment_distance(x, other) - want).abs() < 1e-5,
                "{other:?}"
            );
            assert!(
                (segment_distance(other, x) - want).abs() < 1e-5,
                "{other:?}"
            );
        }
    }

    /// The Irisbus Citelis: its left blade is turned twice, its right one once as the arms are.
    #[test]
    fn each_wiper_of_a_bus_keeps_its_own_blade() {
        let citelis = found_at(
            &[
                ("Essuie_glace_g1.o3d", &["wiperpos_l"], 0.78, None),
                (
                    "Essuie_glace_g2.o3d",
                    &["wiperpos_l", "wiperpos_l"],
                    1.01,
                    None,
                ),
                ("Essuie_glace_d1.o3d", &["wiperpos_r"], 0.63, None),
                ("Essuie_glace_d2.o3d", &["wiperpos_r"], 1.07, None),
            ],
            &[
                Vec3::new(-0.6, 5.0, 0.8),
                Vec3::new(-0.6, 5.05, 1.1),
                Vec3::new(0.6, 5.0, 0.8),
                Vec3::new(0.6, 5.05, 1.1),
            ],
        );
        assert_eq!(citelis, [1, 3]);
    }

    #[test]
    fn a_bus_read_anew_with_fewer_meshes_gets_blades_of_its_own() {
        let arm = ("body.o3d", &[][..], 1.0, None);
        let blade = ("wiper.o3d", &["wiperpos"][..], 1.0, None);
        let read = |meshes: &[(&str, &[&str], f32, Option<&str>)]| {
            let mut ty = bus(meshes);
            ty.def.path = PathBuf::from("read_anew.bus");
            blades(&ty).iter().map(|b| b.mesh).collect::<Vec<_>>()
        };
        assert_eq!(read(&[arm, blade]), [1]);
        assert_eq!(read(&[blade]), [0]);
    }

    /// The meshes of real buses, as their model files list them (#4924).
    #[test]
    fn blades_named_in_another_language_are_found_by_what_moves_them() {
        // Jelcz 120M3: LS and PS are the washer's water.
        let jelcz = found(&[
            ("wycieraczkaP.o3d", &["wiperpos_right"], 0.8, None),
            ("wycieraczkaL.o3d", &["wiperpos_left"], 0.87, None),
            (
                "DW.o3d",
                &["cockpit_wischer_drehschalter", "cockpit_blinkerhebel"],
                0.3,
                None,
            ),
            ("LS.o3d", &["wiperpos_right"], 0.49, Some("wiper_wash")),
            ("PS.o3d", &["wiperpos_left"], 0.49, Some("wiper_wash")),
        ]);
        assert_eq!(jelcz, [0, 1]);
        // Urbino III: two arms (ramie) carry each blade (pioro).
        let urbino = found_at(
            &[
                ("Wycieraczki_Ramie_Lb1.o3d", &["wiperpos"], 0.74, None),
                ("Wycieraczki_Ramie_Lb2.o3d", &["wiperpos"], 0.74, None),
                (
                    "Wycieraczki_Pioro_L.o3d",
                    &["wiperpos", "wiperpos"],
                    0.76,
                    None,
                ),
            ],
            &[
                Vec3::new(-0.05, 5.0, 0.8),
                Vec3::new(0.05, 5.0, 0.8),
                Vec3::new(0.0, 5.05, 1.1),
            ],
        );
        assert_eq!(urbino, [2]);
        // Sprinter: a spoiler on each blade.
        let sprinter = found(&[
            ("dv_l.o3d", &["wiperpos"], 0.62, None),
            ("extra_spoiler_1.o3d", &["wiperpos"], 0.17, None),
        ]);
        assert_eq!(sprinter, [0]);
    }

    #[test]
    fn a_blade_named_as_a_wiper_is_still_the_only_one() {
        let man = found(&[
            (
                "N92_Wischerblatt_R.o3d",
                &["wiperpos", "wiperpos"],
                0.66,
                None,
            ),
            ("N92_Wischerarm_1R.o3d", &["wiperpos"], 0.7, None),
            (
                "other.o3d",
                &["wiperpos", "wiperpos", "wiperpos"],
                0.7,
                None,
            ),
        ]);
        assert_eq!(man, [0]);
        // (nothing a wiper variable moves: no blade)
        assert!(found(&[("tuer.o3d", &["door_0"], 0.8, None)]).is_empty());
    }
}
