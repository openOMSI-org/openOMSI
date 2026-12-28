use super::*;
use super::{
    config::{self, Bus, Mesh, Part},
    cti::{Catalog, Paint, Variable},
    oft::Registry,
};
use image::RgbaImage;
use rayon::prelude::*;
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Source {
    pub part: usize,
    pub name: String,
    pub trans: String,
    pub opaque: bool,
    pub script: Option<usize>,
    pub direct: bool,
    pub text_decal: bool,
}
#[derive(Default)]
struct Sources {
    ids: HashMap<Source, usize>,
    all: Vec<Source>,
}
impl Sources {
    fn add(&mut self, s: Source) -> Option<usize> {
        if s.name.is_empty() && s.script.is_none() {
            return None;
        }
        Some(*self.ids.entry(s.clone()).or_insert_with(|| {
            let i = self.all.len();
            self.all.push(s);
            i
        }))
    }
}
struct EvalState {
    envs: Vec<Env>,
    visible: Vec<bool>,
    signals: Vec<Env>,
    live_writes: HashSet<String>,
}
struct DeltaSpot {
    p: Point,
    r#box: [Point; 2],
    normal: Point,
    area: f32,
    ids: Vec<usize>,
}
struct ProbeOut<'a> {
    var: &'a cti::Variable,
    active: bool,
    options: Vec<String>,
    toggled: Vec<usize>,
    inside: Option<bool>,
    spots: Vec<DeltaSpot>,
}

#[derive(Default)]
struct Screens {
    by_part: Vec<Vec<RgbaImage>>,
    fonts: Vec<String>,
    key: String,
}
pub struct Vehicle {
    pub catalog: Catalog,
    pub meshes: Vec<Mesh>,
    pub parts: Vec<Part>,
    pub sources: Vec<Source>,
    pub body_bounds: Vec<[Point; 2]>,
    pub meta: Value,
    pub blob: Mutex<Vec<u8>>,

    fonts: Mutex<Registry>,
    screens: Mutex<Arc<Screens>>,
    // Short-lived, independent destination display for option thumbnails.
    preview_screens: Mutex<Arc<Screens>>,
}
fn fnv_feed(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x00000100000001B3);
    }
    h
}
fn mat_sig(base: &str, trans: &str, color: [f32; 4], blend: bool, cut: bool, script: bool) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    h = fnv_feed(h, base.as_bytes());
    h = fnv_feed(h, b"|");
    h = fnv_feed(h, trans.as_bytes());
    let q = [
        (color[0].clamp(0., 1.) * 31.).round() as u8,
        (color[1].clamp(0., 1.) * 31.).round() as u8,
        (color[2].clamp(0., 1.) * 31.).round() as u8,
        (color[3].clamp(0., 1.) * 31.).round() as u8,
        (blend as u8) | ((cut as u8) << 1) | ((script as u8) << 2),
    ];
    fnv_feed(h, &q)
}
fn stage_signal_on(k: &str, light: u8, val: Option<f64>) -> bool {
    if has(
        k,
        "fern|brake|brem|blinker|rueckfahr|reverse|warn|nebel|fog",
    ) {
        return false;
    }
    if has(k, "abbl|fahrlicht|headlight|lowbeam") {
        return light == 2;
    }
    if k.is_empty()
        || has(
            k,
            "stand|beleuchtung|innenlicht|elec_busbar|licht_an|marker|parking|begrenz|light_main|schluss|tail|tagfahr",
        )
    {
        return light > 0;
    }
    val.unwrap_or(0.0) > 0.0
}
fn mesh_renderable(m: &Mesh, signals: &[Env]) -> bool {
    if m.area <= 1e-6 {
        return false;
    }
    if m.has_opaque_sub {
        return true;
    }
    m.sub_scales
        .iter()
        .any(|sc| signals[m.part].get(sc).copied().unwrap_or(1.0) > 0.005)
}
fn tri_visible(m: &Mesh, t: &config::CompactTri, signals: &[Env]) -> bool {
    t.script || t.scale.is_empty() || signals[m.part].get(&t.scale).copied().unwrap_or(1.0) > 0.005
}
fn tri_exact_hash(center: Point, normal: Point, area: f32, mat_hash: u64) -> u64 {
    let mut h = mat_hash;
    let q = [
        (center[0] * 100.).round() as i32,
        (center[1] * 100.).round() as i32,
        (center[2] * 100.).round() as i32,
        (normal[0] * 20.).round() as i32,
        (normal[1] * 20.).round() as i32,
        (normal[2] * 20.).round() as i32,
        (area * 500.).round() as i32,
    ];
    for v in q {
        h = fnv_feed(h, &v.to_le_bytes());
    }
    h
}
fn is_int_mesh_path(file: &str) -> bool {
    let s = file.to_lowercase();
    has(
        &s,
        "/int/|\\int\\|_int.|_int_|interier|innen|cockpit|chocpit|palubka|kabina|cab/|fahrer|seat|sitz|ibis|ticket|salon|dashboard|dash13|rail|kasse|gardine|teppich|ablage|rollo|roleta|lenkrad|tacho|strop|zahltisch|button|tlacitka|kontrolky|panel_|dash_mirror|cab_mirror|fahrerspiegel|innenspiegel|doorslight",
    )
}
// Symmetric geometric + material triangle difference between `off_ids` and `on_ids`.
// Identical copy-pasted geometry (e.g. unchanged lower headlights in Stadt vs UE front
// meshes, or unchanged roof sheet around an AC cutout) cancels out 1-to-1.
fn diff_tris<'a>(
    meshes: &'a [Mesh],
    off_ids: &[usize],
    sig_off: &[Env],
    on_ids: &[usize],
    sig_on: &[Env],
) -> Vec<(usize, &'a config::CompactTri)> {
    let mut off_tris: Vec<(usize, &'a config::CompactTri)> = vec![];
    for &mi in off_ids {
        let m = &meshes[mi];
        for t in &m.tris {
            if tri_visible(m, t, sig_off) {
                off_tris.push((mi, t));
            }
        }
    }
    let mut on_tris: Vec<(usize, &'a config::CompactTri)> = vec![];
    for &mi in on_ids {
        let m = &meshes[mi];
        for t in &m.tris {
            if tri_visible(m, t, sig_on) {
                on_tris.push((mi, t));
            }
        }
    }
    if off_tris.is_empty() {
        return on_tris;
    }
    if on_tris.is_empty() {
        return off_tris;
    }
    // Fast O(1) exact-quantized cancellation pass eliminates 98%+ of copy-pasted triangles immediately
    let mut on_counts: HashMap<u64, Vec<usize>> = HashMap::with_capacity(on_tris.len());
    for (idx, (_, t)) in on_tris.iter().enumerate() {
        on_counts.entry(t.exact_hash).or_default().push(idx);
    }
    let mut on_matched = vec![false; on_tris.len()];
    let mut rem_off: Vec<(usize, &'a config::CompactTri)> = vec![];
    for &(mi, t1) in &off_tris {
        if let Some(list) = on_counts.get_mut(&t1.exact_hash)
            && let Some(j) = list.pop()
        {
            on_matched[j] = true;
            continue;
        }
        rem_off.push((mi, t1));
    }
    let mut rem_on: Vec<(usize, &'a config::CompactTri)> = vec![];
    for (j, item) in on_tris.into_iter().enumerate() {
        if !on_matched[j] {
            rem_on.push(item);
        }
    }
    if rem_off.is_empty() {
        return rem_on;
    }
    if rem_on.is_empty() {
        return rem_off;
    }
    // Fuzzy 27-neighbor spatial cancellation on remaining boundary/jitter triangles (capped for speed)
    if rem_off.len().min(rem_on.len()) > 4000 {
        rem_off.extend(rem_on);
        return rem_off;
    }
    const CELL: f32 = 0.025;
    let key_of = |p: Point| -> (i32, i32, i32) {
        (
            (p[0] / CELL).floor() as i32,
            (p[1] / CELL).floor() as i32,
            (p[2] / CELL).floor() as i32,
        )
    };
    let mut grid: HashMap<(i32, i32, i32), Vec<usize>> = HashMap::with_capacity(rem_on.len());
    for (idx, (_, t)) in rem_on.iter().enumerate() {
        grid.entry(key_of(t.center)).or_default().push(idx);
    }
    let mut rem_on_matched = vec![false; rem_on.len()];
    let mut out: Vec<(usize, &'a config::CompactTri)> = vec![];
    for &(mi, t1) in &rem_off {
        let (cx, cy, cz) = key_of(t1.center);
        let mut found = None;
        'search: for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let Some(bucket) = grid.get(&(cx + dx, cy + dy, cz + dz)) else {
                        continue;
                    };
                    for &j in bucket.iter().take(24) {
                        if rem_on_matched[j] {
                            continue;
                        }
                        let t2 = rem_on[j].1;
                        if t1.mat_hash != t2.mat_hash {
                            continue;
                        }
                        let d0 = t1.center[0] - t2.center[0];
                        let d1 = t1.center[1] - t2.center[1];
                        let d2 = t1.center[2] - t2.center[2];
                        if d0 * d0 + d1 * d1 + d2 * d2 > 0.015 * 0.015 {
                            continue;
                        }
                        let dot = t1.normal[0] * t2.normal[0]
                            + t1.normal[1] * t2.normal[1]
                            + t1.normal[2] * t2.normal[2];
                        if dot < 0.94 {
                            continue;
                        }
                        if (t1.area - t2.area).abs() > t1.area.max(t2.area) * 0.18 + 1e-5 {
                            continue;
                        }
                        found = Some(j);
                        break 'search;
                    }
                }
            }
        }
        if let Some(j) = found {
            rem_on_matched[j] = true;
        } else {
            out.push((mi, t1));
        }
    }
    for (j, item) in rem_on.into_iter().enumerate() {
        if !rem_on_matched[j] {
            out.push(item);
        }
    }
    out
}
// An AC variant may replace the entire roof skin and several windows in one
// operation. Estimate the roof height from the broad, upward facing sheet of
// each affected section. Work on the original triangles here, since much of
// that sheet can already have been cancelled out in diff_tris.
fn focus_roof_equipment(
    tris: &mut Vec<(usize, &config::CompactTri)>,
    meshes: &[Mesh],
    bodies: &[[Point; 2]],
) {
    let mut seen = HashSet::new();
    let mut levels = vec![BTreeMap::<i32, f32>::new(); bodies.len()];
    for &(id, _) in tris.iter() {
        if !seen.insert(id) {
            continue;
        }
        let m = &meshes[id];
        let [lo, hi] = bodies[m.part];
        let length = hi[2] - lo[2];
        if m.bounds[1][2] - m.bounds[0][2] < length * 0.65 {
            continue;
        }
        let top = hi[1] - (hi[1] - lo[1]) * 0.20;
        for t in &m.tris {
            if t.center[1] > top && t.normal[1] > 0.9 {
                let bin = (t.center[1] * 20.).round() as i32;
                *levels[m.part].entry(bin).or_default() += t.area;
            }
        }
    }
    let floors: Vec<_> = levels
        .into_iter()
        .zip(bodies)
        .map(|(bins, [lo, hi])| {
            let footprint = (hi[0] - lo[0]) * (hi[2] - lo[2]);
            bins.into_iter()
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .filter(|(_, area)| *area > footprint * 0.20)
                .map(|(bin, _)| bin as f32 / 20. + 0.04)
        })
        .collect();
    if floors.iter().all(Option::is_none) {
        return;
    }
    let raised = |(id, t): &(usize, &config::CompactTri)| {
        floors[meshes[*id].part].is_some_and(|y| t.center[1] > y)
    };
    // Fall back to the normal comparison for flush units or tiny protrusions.
    if tris
        .iter()
        .copied()
        .filter(raised)
        .map(|(_, t)| t.area)
        .sum::<f32>()
        > 0.12
    {
        tris.retain(raised);
    }
}

fn cluster_spots(tris: &[(usize, &config::CompactTri)], door: bool) -> Vec<DeltaSpot> {
    if tris.is_empty() {
        return vec![];
    }
    struct CellAcc {
        bb: [Point; 2],
        p_sum: [f64; 3],
        n_sum: [f64; 3],
        area: f64,
        ids: HashSet<usize>,
    }
    const VOX: f32 = 0.22;
    // Stable traversal keeps location order and thumbnail cache keys repeatable.
    let mut cells: BTreeMap<(i32, i32, i32), CellAcc> = BTreeMap::new();
    for &(mi, t) in tris {
        let k = (
            (t.center[0] / VOX).floor() as i32,
            (t.center[1] / VOX).floor() as i32,
            (t.center[2] / VOX).floor() as i32,
        );
        let tb = [t.lo, t.hi];
        let a = t.area as f64;
        let acc = cells.entry(k).or_insert_with(|| CellAcc {
            bb: empty(),
            p_sum: [0.; 3],
            n_sum: [0.; 3],
            area: 0.,
            ids: HashSet::new(),
        });
        merge(&mut acc.bb, tb);
        for d in 0..3 {
            acc.p_sum[d] += t.center[d] as f64 * a;
            acc.n_sum[d] += t.normal[d] as f64 * a;
        }
        acc.area += a;
        acc.ids.insert(mi);
    }
    let gap = if door { 1.35 } else { 0.42 };
    let mut groups: Vec<CellAcc> = vec![];
    for (_, cell) in cells {
        let mut cur = cell;
        let mut i = groups.len();
        while i > 0 {
            i -= 1;
            let other = &groups[i];
            let overlaps = (0..3).all(|d| {
                cur.bb[0][d] - gap <= other.bb[1][d] && cur.bb[1][d] + gap >= other.bb[0][d]
            });
            if overlaps {
                let o = groups.swap_remove(i);
                merge(&mut cur.bb, o.bb);
                for d in 0..3 {
                    cur.p_sum[d] += o.p_sum[d];
                    cur.n_sum[d] += o.n_sum[d];
                }
                cur.area += o.area;
                cur.ids.extend(o.ids);
            }
        }
        groups.push(cur);
    }
    let max_area = groups.iter().map(|g| g.area).fold(0.0f64, f64::max);
    let min_keep = if max_area > 0.08 {
        max_area * 0.06
    } else {
        max_area * 0.05
    };
    let mut spots: Vec<DeltaSpot> = groups
        .into_iter()
        .filter(|g| g.area >= min_keep)
        .map(|g| {
            let inv = if g.area > 1e-9 { 1.0 / g.area } else { 1.0 };
            let p = [
                (g.p_sum[0] * inv) as f32,
                (g.p_sum[1] * inv) as f32,
                (g.p_sum[2] * inv) as f32,
            ];
            let nlen =
                (g.n_sum[0] * g.n_sum[0] + g.n_sum[1] * g.n_sum[1] + g.n_sum[2] * g.n_sum[2])
                    .sqrt();
            let normal = if nlen > 1e-6 {
                [
                    (g.n_sum[0] / nlen) as f32,
                    (g.n_sum[1] / nlen) as f32,
                    (g.n_sum[2] / nlen) as f32,
                ]
            } else {
                [0., 0., 0.]
            };
            let mut ids: Vec<usize> = g.ids.into_iter().collect();
            ids.sort_unstable();
            DeltaSpot {
                p,
                r#box: g.bb,
                normal,
                area: g.area as f32,
                ids,
            }
        })
        .collect();
    // Primary visual tier first (spots >= 35% of max changed area), then front-to-back, right-to-left
    let primary_thresh = (max_area * 0.35) as f32;
    spots.sort_by(|a, b| {
        let ta = a.area >= primary_thresh;
        let tb = b.area >= primary_thresh;
        tb.cmp(&ta)
            .then_with(|| a.p[2].total_cmp(&b.p[2]))
            .then_with(|| b.p[0].total_cmp(&a.p[0]))
    });
    spots.truncate(8);
    spots
}
fn merge(b: &mut [Point; 2], src: [Point; 2]) {
    for k in 0..3 {
        b[0][k] = b[0][k].min(src[0][k]);
        b[1][k] = b[1][k].max(src[1][k]);
    }
}
fn empty() -> [Point; 2] {
    [[f32::MAX; 3], [f32::MIN; 3]]
}
fn center(b: [Point; 2]) -> Point {
    std::array::from_fn(|i| (b[0][i] + b[1][i]) / 2.)
}
fn weather(file: &str, tex: &str, scale: &str) -> bool {
    let s = format!("{} {tex} {scale}", file.to_lowercase());
    !has(
        &s,
        "fog_light|foglight|nebel|rain_sensor|rainsensor|snowchain",
    ) && (has(
        &s,
        "regen|rain|dreck|dirt|schmutz|grime|beschlag|frost|mist|window_fog|glass_fog|scheibe_fog|fenster_fog|snow|schnee|condens|wischwasser",
    ) || has(scale, "wet|fog|spray|dust|humid|wisch|splash|moisture|mud"))
}
fn classify(c: &mut Catalog, parts: &[Part], meshes: &[Mesh]) {
    let mut links: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, m) in meshes.iter().enumerate() {
        if m.bounds[0][0] > m.bounds[1][0] {
            continue;
        }
        for cond in m.visible.iter().flatten() {
            let key = &cond.var;
            links.entry(key.clone()).or_default().push(i);
            if cti::candidate(key) || c.vars.contains_key(key) {
                let v = c.var(key);
                v.options.entry(cond.lo.to_string()).or_default();
                if let Some(hi) = cond.hi {
                    for n in (cond.lo as i32)..=(hi.min(cond.lo + 16.) as i32) {
                        v.options.entry(n.to_string()).or_default();
                    }
                }
            }
        }
        for h in m.hints.values() {
            for k in h
                .swaps
                .iter()
                .chain(h.lights.iter())
                .map(|t| &t.0)
                .chain([&h.scale, &h.change])
            {
                if !k.is_empty() {
                    links.entry(k.clone()).or_default().push(i);
                }
            }
        }
    }
    for (k, v) in &mut c.vars {
        v.category = cti::category(v);
        v.options.entry("0".into()).or_default();
        if !v.from_paint && cti::onboard(k) && !k.starts_with("vis_") && !k.starts_with("setvar_") {
            continue;
        }
        if k == "matrix_variante"
            && parts
                .iter()
                .any(|p| p.program.has_macro("matrix_writeterminus_lawo"))
        {
            for (index, text) in ["LAWO", "Gorba", "Aesys"].iter().enumerate() {
                v.options.insert(index.to_string(), text.to_string());
            }
        }
        if k.contains("_ist_sst") {
            v.options.insert("0".into(), "内摆门 · IST".into());
            v.options.insert("1".into(), "塞拉门 · SST".into());
        }
        let mut keys = HashSet::from([k.clone()]);
        if let Some(tail) = k.strip_prefix("vis_") {
            for p in ["visvar_", "visvar2_", "visvarvis_"] {
                keys.insert(format!("{p}{tail}"));
            }
        }
        // Prefer conditions directly bound to this control. Transitive script
        // dependencies also include switches and lamps in unrelated locations.
        let direct: Vec<_> = keys
            .iter()
            .filter_map(|key| links.get(key))
            .flatten()
            .copied()
            .collect();
        for _ in 0..5 {
            let n = keys.len();
            for key in keys.clone() {
                for p in parts {
                    if let Some(ds) = p.program.deps.get(&key) {
                        keys.extend(
                            ds.iter()
                                .filter(|d| {
                                    d.starts_with("vis")
                                        || links.contains_key(*d)
                                        || d.starts_with("matrix")
                                })
                                .cloned(),
                        );
                    }
                }
            }
            if n == keys.len() || keys.len() > 80 {
                break;
            }
        }
        for name in &keys {
            if let Some(indices) = links.get(name) {
                v.targets.extend(indices)
            }
        }
        v.matrix = (has(k, "matrix|zielanzeige|destination_display")
            && (v.from_paint
                || !v.targets.is_empty()
                || parts.iter().any(|p| p.program.matrix.contains(k))))
            // A display script can also read unrelated door and dashboard controls.
            || (!direct.is_empty()
                && direct.iter().all(|&i| meshes[i].display)
                && !cti::onboard(k)
                && parts.iter().any(|p| p.program.matrix.contains(k)));
        if matches!(k.as_str(), "vis_cg_buttons_front" | "vis_cg_not_in_2_door")
            && v.from_paint
            && v.options.len() == 1
            && parts.iter().any(|p| p.program.reads.contains(k))
        {
            v.options.entry("1".into()).or_default();
        }
        if !direct.is_empty() && !k.contains("doortype_") {
            v.targets = direct;
        }
        if k.contains("doortype_") {
            v.targets
                .retain(|&i| has(&meshes[i].file.to_lowercase(), "door|tuer|tür"));
        }
        let directional = has(k, "pos_left|pos_right|pos_rear|pos_front");
        let trailer = directional && k.contains("_trail");
        if trailer {
            v.targets.retain(|&i| meshes[i].part > 0);
        }
        if v.matrix && (!directional || (v.targets.is_empty() && !trailer)) {
            let mut idx: Vec<_> = meshes
                .iter()
                .enumerate()
                .filter(|(_, m)| m.display && m.part == 0 && m.bounds[0][0] <= m.bounds[1][0])
                .map(|(i, _)| i)
                .collect();
            idx.sort_by(|a, b| {
                center(meshes[*a].bounds)[2].total_cmp(&center(meshes[*b].bounds)[2])
            });
            if !idx.is_empty() {
                v.targets = idx;
            }
        }
        if !v.matrix || directional {
            v.targets.sort_unstable();
            v.targets.dedup();
        }
    }
}
#[path = "anchors.rs"]
mod anchors;
impl Vehicle {
    pub fn load(root: &Path, file: &str) -> Result<Self> {
        let mut path = root.join(file);
        if !matches!(ext(&path).as_str(), "bus" | "ovh")
            || inside(&root.join("Vehicles"), &path).is_none()
        {
            return Err("车辆路径无效".into());
        }
        let mut catalog = Catalog::default();
        let mut parts = vec![];
        let mut meshes = vec![];
        let mut lights = vec![];
        let mut warnings = vec![];
        let mut offset = [0.; 3];
        let mut back = None::<Point>;
        let mut visited = HashSet::new();
        let main = Bus::parse(root, &path)?;
        for i in 0..4 {
            if !visited.insert(path.canonicalize().map_err(|e| e.to_string())?) {
                break;
            }
            let b = Bus::parse(root, &path)?;
            if i > 0 {
                let delta = if let (Some(b), Some(f)) = (back, b.front) {
                    std::array::from_fn(|k| b[k] - f[k])
                } else {
                    [0., 0., 9.]
                };
                for k in 0..3 {
                    offset[k] += delta[k]
                }
            }
            parts.push(config::load(
                root,
                &b,
                (i, offset),
                &mut catalog,
                &mut meshes,
                &mut lights,
                &mut warnings,
            )?);
            if b.trailer.is_empty() {
                break;
            }
            back = b.back;
            path = b.dir.join(&b.trailer);
            if inside(&root.join("Vehicles"), &path).is_none() {
                warnings.push(format!("未找到后车 {}", b.trailer));
                break;
            }
        }
        if meshes.is_empty() {
            return Err("此车没有可用的 O3D 网格".into());
        }
        if catalog.paints.is_empty() {
            catalog.paints.push(Paint {
                name: main.paint.clone(),
                ..Default::default()
            })
        }
        let start = Instant::now();
        let shapes: Vec<_> = meshes
            .par_iter()
            .map(|m| {
                read_asset(&m.path)
                    .map_err(|e| e.to_string())
                    .and_then(|bytes| o3d::parse(&bytes))
            })
            .collect();
        let mesh_ms = start.elapsed().as_millis();
        // Pre-compute raw & core body shell bounds per part (excluding protruding mirrors/antennas/AC pods)
        let mut part_raw = vec![empty(); parts.len()];
        for (m, res) in meshes.iter().zip(&shapes) {
            if let Ok(g) = res
                && g.bounds[0][0] <= g.bounds[1][0]
            {
                let mut b = g.bounds;
                for p in &mut b {
                    for (v, s) in p.iter_mut().zip(m.offset) {
                        *v += s;
                    }
                }
                merge(&mut part_raw[m.part], b);
            }
        }
        let mut body_bounds = vec![empty(); parts.len()];
        let mut body_ys: Vec<Vec<f32>> = vec![vec![]; parts.len()];
        for (m, res) in meshes.iter().zip(&shapes) {
            if let Ok(g) = res
                && g.bounds[0][0] <= g.bounds[1][0]
                && !has(
                    &m.file.to_lowercase(),
                    "mirror|spiegel|antenn|klima|aircon|ac_|cng|dachluk|roof_acc|radar|camera|kamera",
                )
            {
                let mut b = g.bounds;
                for p in &mut b {
                    for (v, s) in p.iter_mut().zip(m.offset) {
                        *v += s;
                    }
                }
                let rlen = (part_raw[m.part][1][2] - part_raw[m.part][0][2]).max(1.0);
                let zspan = b[1][2] - b[0][2];
                let xspan = b[1][0] - b[0][0];
                if zspan >= 0.40 * rlen && xspan >= 1.5 {
                    merge(&mut body_bounds[m.part], b);
                    let step = (g.vertices.len() / 256).max(1);
                    for v in g.vertices.iter().step_by(step) {
                        body_ys[m.part].push(v[1] + m.offset[1]);
                    }
                }
            }
        }
        for ((bb, raw), ys) in body_bounds.iter_mut().zip(&part_raw).zip(&mut body_ys) {
            if bb[0][0] > bb[1][0] {
                *bb = *raw;
            } else if ys.len() >= 32 {
                // Clamp roofline against thin embedded antennas sticking far above the roof
                ys.sort_by(f32::total_cmp);
                let p98 = ys[(ys.len() * 98) / 100];
                if bb[1][1] - p98 > 0.25 {
                    bb[1][1] = p98 + 0.08;
                }
            }
        }

        let (bounds, sources, data, headers) =
            Self::pack(&mut meshes, shapes, &parts, &body_bounds, &mut warnings)?;
        classify(&mut catalog, &parts, &meshes);
        let merged_vars: Vec<_> = catalog.vars.values().collect();
        let meta = json!({"meshes":headers,"bounds":bounds,"bodyBounds":body_bounds[0],"bodyBoundsParts":body_bounds,"lights":lights,"bus":main,"paints":catalog.paints,"vars":merged_vars,"warnings":warnings,"meshMs":mesh_ms});
        let fonts = Mutex::new(Registry::new(root, &main.dir));
        Ok(Self {
            catalog,
            meshes,
            parts,
            sources: sources.all,
            meta,
            body_bounds,
            blob: Mutex::new(data),

            fonts,
            screens: Mutex::default(),
            preview_screens: Mutex::default(),
        })
    }

    fn pack(
        meshes: &mut [Mesh],
        shapes: Vec<Result<o3d::Geometry>>,
        parts: &[Part],
        body_bounds: &[[Point; 2]],
        warnings: &mut Vec<String>,
    ) -> Result<([Point; 2], Sources, Vec<u8>, Vec<Value>)> {
        let mut bounds = empty();
        let mut sources = Sources::default();
        let mut data = Vec::<u8>::new();
        let mut headers = vec![];
        for (m, g) in meshes.iter_mut().zip(shapes) {
            let g = g.unwrap_or_else(|e| {
                warnings.push(format!("{} · {e}", m.file));
                Default::default()
            });
            let mut subs = vec![];
            m.bounds = empty();
            let [blo, bhi] = body_bounds[m.part];
            let mut mesh_area = 0.0f32;
            let mut ext_shell_area = 0.0f32;
            let mut int_face_area = 0.0f32;
            let vo = data.len();
            data.extend_from_slice(bytemuck::cast_slice(&g.vertices));
            let mut occ_counts: HashMap<String, usize> = HashMap::new();
            for (id, indices) in g.indices {
                let mat = g
                    .materials
                    .get(id as usize)
                    .cloned()
                    .unwrap_or_else(|| o3d::Material {
                        tex: String::new(),
                        diffuse: [1.; 4],
                    });
                let base = basename(&mat.tex);
                let occ = *occ_counts
                    .entry(base.clone())
                    .and_modify(|n| *n += 1)
                    .or_insert(0);
                let h = m
                    .hints
                    .get(&(base.clone(), occ))
                    .cloned()
                    .unwrap_or_default();
                if weather(&m.file, &base, &h.scale) {
                    continue;
                }
                let color = h.color.unwrap_or(mat.diffuse);
                let cut = h.alpha == 1 && !h.no_z && h.script.is_none();
                let blend = !cut
                    && (h.alpha == 2
                        || color[3] < 0.98
                        || h.no_z
                        || !h.trans.is_empty()
                        || h.script.is_some());
                let opaque = !blend && !cut && h.alpha == 0;
                let part = m.part;
                let trans_base = basename(&h.trans);
                let mhash = mat_sig(&base, &trans_base, color, blend, cut, h.script.is_some());
                let keep_tris = !m.visible.is_empty() || h.script.is_some() || !h.swaps.is_empty();
                let tri_scale = if blend {
                    h.scale.clone()
                } else {
                    String::new()
                };
                if !blend || h.scale.is_empty() {
                    m.has_opaque_sub = true;
                } else {
                    m.sub_scales.push(h.scale.clone());
                }
                // Measure triangle surface area, exterior hull-skin contact & outward/inward facing
                for tri in indices.as_chunks::<3>().0 {
                    let v0 = g.vertices[tri[0] as usize];
                    let v1 = g.vertices[tri[1] as usize];
                    let v2 = g.vertices[tri[2] as usize];
                    let e1 = [v1[0] - v0[0], v1[1] - v0[1], v1[2] - v0[2]];
                    let e2 = [v2[0] - v0[0], v2[1] - v0[1], v2[2] - v0[2]];
                    let cr = [
                        e1[1] * e2[2] - e1[2] * e2[1],
                        e1[2] * e2[0] - e1[0] * e2[2],
                        e1[0] * e2[1] - e1[1] * e2[0],
                    ];
                    let len = (cr[0] * cr[0] + cr[1] * cr[1] + cr[2] * cr[2]).sqrt();
                    if len <= 1e-8 {
                        continue;
                    }
                    let a = 0.5 * len;
                    let n = [cr[0] / len, cr[1] / len, cr[2] / len];
                    let q = [
                        (v0[0] + v1[0] + v2[0]) / 3.0 + m.offset[0],
                        (v0[1] + v1[1] + v2[1]) / 3.0 + m.offset[1],
                        (v0[2] + v1[2] + v2[2]) / 3.0 + m.offset[2],
                    ];
                    mesh_area += a;
                    let outside = q[0] < blo[0] - 0.02
                        || q[0] > bhi[0] + 0.02
                        || q[1] > bhi[1] + 0.02
                        || q[2] < blo[2] - 0.02
                        || q[2] > bhi[2] + 0.02;
                    let skin_out = (q[0] <= blo[0] + 0.10 && n[0] < -0.25)
                        || (q[0] >= bhi[0] - 0.10 && n[0] > 0.25)
                        || (q[2] <= blo[2] + 0.26 && n[2] < -0.25)
                        || (q[2] >= bhi[2] - 0.26 && n[2] > 0.25)
                        || (q[1] >= bhi[1] - 0.16 && n[1] > 0.30)
                        || (q[1] <= blo[1] + 0.90
                            && ((q[0] <= blo[0] + 0.28 && n[0] < -0.20)
                                || (q[0] >= bhi[0] - 0.28 && n[0] > 0.20)));
                    let skin_in = (q[0] <= blo[0] + 0.16 && n[0] > 0.35)
                        || (q[0] >= bhi[0] - 0.16 && n[0] < -0.35)
                        || (q[2] <= blo[2] + 0.45 && n[2] > 0.35)
                        || (q[2] >= bhi[2] - 0.45 && n[2] < -0.35)
                        || (q[1] >= bhi[1] - 0.35 && n[1] < -0.35);
                    let deep_in = q[0] > blo[0] + 0.14
                        && q[0] < bhi[0] - 0.14
                        && q[1] > blo[1] + 0.35
                        && q[1] < bhi[1] - 0.16
                        && q[2] > blo[2] + 0.30
                        && q[2] < bhi[2] - 0.30;
                    if outside || skin_out {
                        ext_shell_area += a;
                    } else if skin_in || deep_in {
                        int_face_area += a;
                    }
                    if keep_tris {
                        let lo = [
                            v0[0].min(v1[0]).min(v2[0]) + m.offset[0],
                            v0[1].min(v1[1]).min(v2[1]) + m.offset[1],
                            v0[2].min(v1[2]).min(v2[2]) + m.offset[2],
                        ];
                        let hi = [
                            v0[0].max(v1[0]).max(v2[0]) + m.offset[0],
                            v0[1].max(v1[1]).max(v2[1]) + m.offset[1],
                            v0[2].max(v1[2]).max(v2[2]) + m.offset[2],
                        ];
                        m.tris.push(config::CompactTri {
                            center: q,
                            lo,
                            hi,
                            normal: n,
                            area: a,
                            mat_hash: mhash,
                            exact_hash: tri_exact_hash(q, n, a, mhash),
                            ext: outside || skin_out,
                            scale: tri_scale.clone(),
                            script: h.script.is_some(),
                        });
                    }
                }
                let source = Source {
                    part,
                    name: mat.tex.clone(),
                    trans: h.trans,
                    opaque,
                    script: h.script,
                    direct: h.direct,
                    // SD85 uses a white text atlas for the plate without texadress_clamp.
                    text_decal: (h.clamp || base == "kennzeichen.bmp") && h.text.is_some() && blend,
                };
                let tex = sources.add(source.clone());
                let ctc = parts.iter().any(|p| {
                    p.lookup.ctc.contains_key(&base)
                        || (!trans_base.is_empty() && p.lookup.ctc.contains_key(&trans_base))
                });
                let mut uv = [1e10f32, -1e10, 1e10, -1e10];
                if h.script.is_some() {
                    for &i in &indices {
                        let v = g.vertices[i as usize];
                        uv = [
                            uv[0].min(v[6]),
                            uv[1].max(v[6]),
                            uv[2].min(v[7]),
                            uv[3].max(v[7]),
                        ]
                    }
                    let name = format!("{} {base}", m.file.to_lowercase());
                    m.display |= !has(
                        &name,
                        "ibis|ticket|kasse|drucker|atron|almex|cockpit|display_innen|display_int|display_i_|disp_mid|innenanzeige|interior_display|bordrechner|heiz",
                    ) && (!h.direct
                        || has(&name, "matrix|ziel|led_|lawo|gorba|aesys"));
                }
                let lum: Vec<_> = h
                    .lights
                    .iter()
                    .map(|(k, n)| {
                        (
                            k,
                            sources.add(Source {
                                name: n.clone(),
                                opaque: true,
                                trans: String::new(),
                                script: None,
                                direct: false,
                                text_decal: false,
                                part,
                            }),
                        )
                    })
                    .collect();
                let swaps: Vec<_> = h
                    .swaps
                    .iter()
                    .map(|(k, n)| {
                        (
                            k,
                            sources.add(Source {
                                name: n.clone(),
                                ..source.clone()
                            }),
                        )
                    })
                    .collect();
                let start = data.len();
                data.extend_from_slice(bytemuck::cast_slice(&indices));
                subs.push(json!({"io":start,"n":indices.len(),"color":color,"tex":tex,"ctc":ctc,"blend":blend,"twoSided":h.two_sided,"clamp":h.clamp,"cut":cut,"scale":h.scale,"lights":lum,"swaps":swaps,"script":h.script,"uv":uv}));
            }
            if !subs.is_empty() {
                m.bounds = g.bounds;
                m.area = mesh_area;
                m.ext_shell_area = ext_shell_area;
                m.int_face_area = int_face_area;
                for p in &mut m.bounds {
                    for (value, shift) in p.iter_mut().zip(m.offset) {
                        *value += shift
                    }
                }
                merge(&mut bounds, m.bounds)
            }
            headers.push(json!({"file":m.file,"vp":m.vp,"part":m.part,"offset":m.offset,"vo":vo,"vn":g.vertices.len(),"subs":subs,"id":m.ident,"parent":m.parent,"motion":m.motions,"pivot":g.pivot,"axis":g.axis,"mirrored":g.mirrored,"display":m.display}));
        }
        if bounds[0][0] > bounds[1][0] {
            return Err("没有成功读取网格，请检查车型资源".into());
        }

        Ok((bounds, sources, data, headers))
    }
    pub fn paint(&self, name: &str) -> Result<&Paint> {
        self.catalog
            .paints
            .iter()
            .find(|p| p.name == name)
            .ok_or_else(|| "涂装不存在".into())
    }
    pub fn base(&self, paint: &Paint, vars: &Vars) -> Env {
        paint
            .defaults
            .iter()
            .chain(vars.iter())
            .map(|(k, v)| (k.to_lowercase(), num(v)))
            .collect()
    }
    pub fn draw_displays(&self, base: &Env, line: &str, dest: &str, preview: bool) -> Vec<String> {
        let mut lock = if preview {
            &self.preview_screens
        } else {
            &self.screens
        }
        .lock()
        .unwrap();
        let key = format!(
            "{line:?}{dest:?}{:?}",
            base.iter()
                .filter(|(k, _)| self.catalog.vars.get(*k).is_some_and(|v| v.matrix))
                .collect::<BTreeMap<_, _>>()
        );
        if lock.key != key {
            let mut s = Screens {
                key,
                ..Default::default()
            };
            let mut fonts = self.fonts.lock().unwrap();
            for p in &self.parts {
                let (mut canvases, used) = p.program.render(base, &mut fonts, &p.sizes, line, dest);
                if p.text_displays.iter().any(Option::is_some) {
                    canvases.resize_with(p.sizes.len(), RgbaImage::default);
                    for slot in &p.text_displays {
                        let mut canvas = RgbaImage::default();
                        if let Some(spec) = slot {
                            let id = fonts.id(&spec.font);
                            if let Some(font) = fonts.get(id as usize) {
                                let [w, h] = spec.size;
                                canvas = RgbaImage::new(w, h);
                                let text = if spec.destination { dest } else { line };
                                font.draw_centered(&mut canvas, text, spec.color);
                                s.fonts.push(spec.font.clone());
                            }
                        }
                        canvases.push(canvas);
                    }
                }
                s.by_part.push(canvases);
                s.fonts.extend(used);
            }
            *lock = Arc::new(s)
        }
        lock.fonts.clone()
    }
    pub fn resolve(&self, part: usize, name: &str, paint: &Paint) -> Option<PathBuf> {
        if name.is_empty() {
            return None;
        }
        self.parts[part]
            .lookup
            .resolve(name, Some(paint))
            .or_else(|| {
                self.parts
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != part)
                    .find_map(|(_, p)| p.lookup.resolve(name, Some(paint)))
            })
    }
    pub fn texture(&self, id: usize, paint_idx: usize) -> Option<Vec<u8>> {
        self.texture_for(id, paint_idx, false)
    }
    pub fn texture_for(&self, id: usize, paint_idx: usize, preview: bool) -> Option<Vec<u8>> {
        let s = self.sources.get(id)?;
        let paint = self.catalog.paints.get(paint_idx)?;
        let get = |name: &str| texture::load(&self.resolve(s.part, name, paint)?);
        let img = if let Some(i) = s.script {
            let scr = if preview {
                &self.preview_screens
            } else {
                &self.screens
            }
            .lock()
            .unwrap()
            .clone();
            let c = scr
                .by_part
                .get(s.part)?
                .get(i)
                .or_else(|| scr.by_part.first()?.get(i))?;
            texture::script(c, if s.direct { None } else { get(&s.name) }, s.direct)?
        } else {
            let mut img = texture::material(get(&s.name)?, get(&s.trans), s.opaque);
            if s.text_decal {
                texture::remove_text_background(&mut img);
            }
            img
        };
        texture::encode(&img)
    }
    fn eval_state(&self, base: &Env, light: u8) -> EvalState {
        let mut visible = Vec::with_capacity(self.meshes.len());
        let mut envs: Vec<Env> = Vec::with_capacity(self.parts.len());
        let mut live_writes = HashSet::new();
        for (i, p) in self.parts.iter().enumerate() {
            let mut state = base.clone();
            for k in [
                "lights_stand",
                "lights_beleuchtung_unterdeck",
                "lights_beleuchtung_oberdeck",
                "elec_busbar_main",
                "lights_abbl",
                "lights_fern",
            ] {
                state.insert(k.into(), lamp(k, light) as u8 as f64);
            }
            let mut env = if i == 0 { Env::new() } else { envs[0].clone() };
            let (out_env, _, writes) = p.program.eval_tracked(&state);
            env.extend(out_env);
            live_writes.extend(writes);
            envs.push(env);
        }
        let mut signals = vec![Env::new(); self.parts.len()];
        for m in &self.meshes {
            let env = &envs[m.part];
            visible.push(m.shown(env));
            for h in m.hints.values() {
                for k in h
                    .lights
                    .iter()
                    .chain(&h.swaps)
                    .map(|a| &a.0)
                    .chain([&h.scale])
                {
                    if !k.is_empty()
                        && let Some(n) = env.get(k)
                    {
                        signals[m.part].insert(k.clone(), *n);
                    }
                }
            }
        }
        EvalState {
            envs,
            visible,
            signals,
            live_writes,
        }
    }

    fn rendered_sig_diff(
        &self,
        vis_a: &[bool],
        sig_a: &[Env],
        vis_b: &[bool],
        sig_b: &[Env],
        light: u8,
        inside_filter: Option<bool>,
    ) -> (Vec<(usize, String, i64)>, Vec<usize>) {
        let mut diff = vec![];
        let mut sig_meshes = vec![];
        for (mi, m) in self.meshes.iter().enumerate() {
            if !vis_a[mi] || !vis_b[mi] || m.area <= 1e-6 {
                continue;
            }
            if let Some(ins) = inside_filter
                && ((ins && m.vp == 1) || (!ins && m.vp == 2))
            {
                continue;
            }
            let mut mesh_changed = false;
            for ((tex_k, occ), h) in &m.hints {
                if !h.scale.is_empty() {
                    let a = sig_a[m.part].get(&h.scale).copied().unwrap_or(1.0);
                    let b = sig_b[m.part].get(&h.scale).copied().unwrap_or(1.0);
                    if (a > 0.005 || b > 0.005) && (a - b).abs() > 0.02 {
                        diff.push((mi, format!("sc:{tex_k}:{occ}"), (b * 100.).round() as i64));
                        mesh_changed = true;
                    }
                }
                if !h.swaps.is_empty() {
                    let sa = h.swaps.iter().position(|(k, _)| {
                        stage_signal_on(k, light, sig_a[m.part].get(k).copied())
                    });
                    let sb = h.swaps.iter().position(|(k, _)| {
                        stage_signal_on(k, light, sig_b[m.part].get(k).copied())
                    });
                    if sa != sb {
                        diff.push((mi, format!("sw:{tex_k}:{occ}"), sb.map_or(-1, |x| x as i64)));
                        mesh_changed = true;
                    }
                }
                if !h.lights.is_empty() {
                    let la = h.lights.iter().position(|(k, _)| {
                        stage_signal_on(k, light, sig_a[m.part].get(k).copied())
                    });
                    let lb = h.lights.iter().position(|(k, _)| {
                        stage_signal_on(k, light, sig_b[m.part].get(k).copied())
                    });
                    if la != lb {
                        diff.push((mi, format!("lt:{tex_k}:{occ}"), lb.map_or(-1, |x| x as i64)));
                        mesh_changed = true;
                    }
                }
            }
            if mesh_changed {
                sig_meshes.push(mi);
            }
        }
        diff.sort();
        (diff, sig_meshes)
    }

    pub fn evaluate_quick(&self, base: &Env, light: u8) -> Value {
        let st = self.eval_state(base, light);
        json!({"visible":st.visible,"signals":st.signals})
    }
}
fn lamp(name: &str, mode: u8) -> bool {
    if name == "lights_fern" {
        false
    } else if has(name, "abbl|lowbeam") {
        mode >= 2
    } else {
        mode >= 1
    }
}
