//! A vehicle's wiper blades and the field each has swept (openOMSI): the player's glass
//! clears its rain where they pass (`omsi_scene::window_wipers`), and every vehicle's road
//! dirt is wiped off the glass they have swept (#1386, `WiperSweep`, the picture's
//! `road_dirt`).

use super::VehicleType;
use glam::{Mat4, Vec3};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

/// A wiper blade: its mesh and the two ends of its rubber, in the mesh's own frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Blade {
    pub mesh: usize,
    pub ends: [Vec3; 2],
}

/// The wiper blades of `ty`: the meshes a wiper variable turns, named as a wiper (not its
/// switch, its motor or the washer), a separate blade before an arm the blade is not part
/// of. Found once per type.
pub fn blades(ty: &VehicleType) -> Arc<Vec<Blade>> {
    static CACHE: std::sync::OnceLock<parking_lot::Mutex<HashMap<PathBuf, Arc<Vec<Blade>>>>> =
        std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| parking_lot::Mutex::new(HashMap::new()));
    if let Some(b) = cache.lock().get(&ty.def.path) {
        return b.clone();
    }
    let found = Arc::new(find_blades(ty));
    cache.lock().insert(ty.def.path.clone(), found.clone());
    found
}

fn find_blades(ty: &VehicleType) -> Vec<Blade> {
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
        let Some(data) = ty.mesh_data(mesh) else {
            continue;
        };
        // Otherwise find the narrow rubber strip, whatever the mesh is named: a plain
        // principal axis tilts towards the arm of a combined mesh and clears the glass at
        // that wrong angle. Keep the axis as a fallback for a mesh made only of rubber.
        let Some(ends) =
            combined_blade_ends(&data.positions).or_else(|| blade_ends(&data.positions))
        else {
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
    let mut cur = i;
    while linked {
        let Some(p) = resolved_parent(defs, cur) else {
            break;
        };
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
        let blades = blades(&self.ty);
        if self.wiper_sweeps.len() != blades.len() {
            self.wiper_sweeps = vec![WiperSweep::default(); blades.len()];
        }
        let liquid = self.host.precip_type != 2.0 || self.host.temperature > 0.0;
        let wet = (liquid && self.host.falling_precip() > 0.0)
            || self.road_dirt.wet > 0.3
            || self.var("wiper_wash").is_some_and(|w| w > 0.0);
        let settle = super::RoadDirt::settle_rate(self.dirt_weather(), self.road_dirt_rate());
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
}
