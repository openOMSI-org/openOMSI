//! A `[tree]`'s two crossed cards cut to their picture, and what stands in for them close by:
//! a round trunk, and the tufts that round out its crown.
use super::*;
use crate::terrain_paint::{SHRUB_CARD_PIVOT, TREE_CARD_PIVOT};
use glam::{Vec2, Vec3};

const GRID: usize = 64;
const TUFTS: usize = 44;
const TUFT_CORNERS: usize = 7;
const TRUNK_SIDES: usize = 8;
const TRUNK_RINGS: usize = 6;
/// The leaves a tree in its autumn picture keeps losing.
const LEAVES: usize = 40;
/// How far off a tree's tufts are drawn, in its own heights: 03_vertex.wgsl starts them at 8, but
/// the few leaves they have there do not show.
const TUFT_REACH: f32 = 6.5;
/// The bend of the windy trees starts at the pivots (`tree_sway`), so rows lie on them.
const ROWS: [f32; 8] = [
    0.0,
    SHRUB_CARD_PIVOT,
    TREE_CARD_PIVOT,
    0.46,
    0.64,
    0.82,
    0.91,
    1.0,
];

/// The season a tree's picture was painted for: OMSI's folder of it.
#[derive(Clone, Copy, PartialEq)]
enum Season {
    Fall,
    Winter,
    Snow,
    Other,
}

impl Season {
    fn of(path: &Path) -> Season {
        let folder = path.parent().and_then(|d| d.file_name());
        let is = |name: &str| folder.is_some_and(|d| d.eq_ignore_ascii_case(name));
        match () {
            _ if is("fall") => Season::Fall,
            _ if is("winter") => Season::Winter,
            _ if is("wintersnow") => Season::Snow,
            _ => Season::Other,
        }
    }
}

/// Whether a tree drops leaves: it shows an autumn picture of its own.
pub(super) fn drops_leaves(picture: &Path) -> bool {
    Season::of(picture) == Season::Fall
}

/// Where a tree's picture has leaves: a grid over it, the top row first.
pub(super) struct TreeShape {
    /// The share of a cell the alpha test keeps.
    cover: Vec<f32>,
    /// Whether anything at all shows in the cell.
    any: Vec<bool>,
    /// How bright its leaves are, against the picture's mean; below nothing for bark.
    light: Vec<f32>,
    season: Season,
}

impl TreeShape {
    /// A picture that fills its card.
    pub(super) fn whole() -> TreeShape {
        TreeShape {
            cover: vec![1.0; GRID * GRID],
            any: vec![true; GRID * GRID],
            light: vec![1.0; GRID * GRID],
            season: Season::Other,
        }
    }

    pub(super) fn of(t: &TextureData) -> TreeShape {
        let size = |l: usize| ((t.width >> l).max(1), (t.height >> l).max(1));
        let level = (0..t.levels.len())
            .rev()
            .find(|&l| size(l).0.min(size(l).1) >= 2 * GRID as u32)
            .unwrap_or(0);
        let (w, h) = size(level);
        let mut texels = vec![0u32; GRID * GRID];
        let mut kept = vec![0u32; GRID * GRID];
        let mut light = vec![0.0f32; GRID * GRID];
        let mut bark = vec![0u32; GRID * GRID];
        let mut any = vec![!t.has_alpha; GRID * GRID];
        if t.has_alpha {
            let rgba = t.format.decode_level(&t.levels[level], w, h, true);
            for (i, p) in rgba.chunks_exact(4).enumerate() {
                let (x, y) = (i % w as usize, i / w as usize);
                let cell = y * GRID / h as usize * GRID + x * GRID / w as usize;
                texels[cell] += 1;
                if p[3] >= 128 {
                    kept[cell] += 1;
                    light[cell] += p[..3].iter().map(|&c| c as f32).sum::<f32>();
                    bark[cell] += u32::from(p[0] as f32 > 1.1 * p[1] as f32);
                }
                any[cell] |= p[3] >= 32;
            }
        }
        let cover = (texels.iter().zip(&kept).zip(&any))
            .map(|((&n, &k), &a)| {
                if n > 0 {
                    k as f32 / n as f32
                } else {
                    f32::from(a)
                }
            })
            .collect();
        let all = kept.iter().sum::<u32>();
        let mean = light.iter().sum::<f32>() / all.max(1) as f32;
        // (where most of the picture is brown or red, those are its leaves)
        let green = bark.iter().sum::<u32>() * 2 < all;
        for ((l, &k), &b) in light.iter_mut().zip(&kept).zip(&bark) {
            *l /= (k as f32 * mean).max(1.0);
            if green {
                *l *= 1.0 - 4.0 * b as f32 / k.max(1) as f32;
            }
        }
        TreeShape {
            cover,
            any,
            light,
            season: Season::Other,
        }
    }

    fn row(z: f32) -> usize {
        (((1.0 - z) * GRID as f32) as usize).min(GRID - 1)
    }

    /// The picture's left and right edge between two heights, a cell of margin included.
    fn edges(&self, z0: f32, z1: f32) -> Option<(f32, f32)> {
        let rows = Self::row(z1)..=Self::row(z0);
        let at = |x: &usize| rows.clone().any(|y| self.any[y * GRID + x]);
        let left = (0..GRID).find(at)?;
        let right = (0..GRID).rev().find(at)?;
        let cell = 1.0 / GRID as f32;
        Some((
            (left as f32 - 1.0).max(0.0) * cell,
            (right as f32 + 2.0).min(GRID as f32) * cell,
        ))
    }

    /// Where the crown's mass begins and ends in a row.
    fn crown_row(&self, y: usize) -> Option<(f32, f32)> {
        let leafy = |x: &usize| self.cover[y * GRID + x] > 0.3;
        let left = (0..GRID).find(leafy)?;
        let right = (0..GRID).rev().find(leafy)?;
        Some((left as f32 / GRID as f32, (right + 1) as f32 / GRID as f32))
    }

    /// How much of the picture round a point is leaves, and how bright they are.
    pub(super) fn leaves_round(&self, u: f32, z: f32, r: f32) -> (f32, f32) {
        let cell = |v: f32| (v * GRID as f32).clamp(0.0, GRID as f32 - 1.0) as usize;
        let (x0, x1) = (cell(u - r), cell(u + r));
        let (y0, y1) = (cell(1.0 - z - r), cell(1.0 - z + r));
        let (mut cover, mut light) = (0.0, 0.0);
        for cell in (y0..=y1).flat_map(|y| (x0..=x1).map(move |x| y * GRID + x)) {
            cover += self.cover[cell];
            light += self.cover[cell] * self.light[cell];
        }
        let cells = ((x1 - x0 + 1) * (y1 - y0 + 1)) as f32;
        (cover / cells, light / cover.max(1e-3))
    }

    /// The rows of the crown (bottom first) with their edges; none for a picture that is no
    /// tree in leaf: bare branches, grass, a sign.
    fn crown(&self) -> Vec<(f32, f32, f32)> {
        let rows: Vec<_> = (0..GRID)
            .rev()
            .filter_map(|y| {
                let (l, r) = self.crown_row(y)?;
                Some((1.0 - (y as f32 + 0.5) / GRID as f32, l, r))
            })
            .collect();
        let width = |r: &(f32, f32, f32)| r.2 - r.1;
        let widest = rows.iter().map(width).fold(0.0, f32::max);
        let middle = rows.iter().position(|r| width(r) == widest).unwrap_or(0);
        // (down to the trunk only: a young tree's stakes stand as wide as a crown)
        let trunk = rows[..middle].iter().rposition(|r| width(r) < 0.4 * widest);
        let crown: Vec<_> = rows
            .into_iter()
            .skip(trunk.map_or(0, |t| t + 1))
            .skip_while(|r| r.0 < 0.1)
            .collect();
        let area: f32 = crown.iter().map(|r| r.2 - r.1).sum();
        let leaves: f32 = crown
            .iter()
            .flat_map(|r| {
                let y = Self::row(r.0) * GRID;
                self.cover[y..y + GRID].iter()
            })
            .sum::<f32>()
            / GRID as f32;
        // (in OMSI's winter pictures the bare branches cover up to 0.67, leaves 0.81 and more)
        let full = match self.season {
            Season::Winter | Season::Snow => 0.75,
            _ => 0.45,
        };
        // (without a trunk it is a bush, up to 0.83 grass or flowers)
        let full = if trunk.is_some() { full } else { 0.85 };
        // (a picture without gaps is a wall or a sign)
        if widest < 0.2
            || area > 0.95 * GRID as f32
            || crown.len() < GRID / 3
            || leaves < full * area
        {
            return Vec::new();
        }
        crown
    }
}

/// A piece of a trunk: how high its middle is, how far beside the card's middle, half as wide.
#[derive(Clone, Copy)]
struct Bark {
    z: f32,
    beside: f32,
    half: f32,
}

impl TreeShape {
    /// The bare trunk under the crown, from the ground up; none where the picture has more
    /// than one trunk down there (stakes, several stems, grass, a bush).
    fn trunk(&self) -> Vec<Bark> {
        let cell = 1.0 / GRID as f32;
        let wide = |y| self.crown_row(y).map_or(0.0, |(l, r)| r - l);
        let widest = (0..GRID).map(wide).fold(0.0, f32::max);
        let mut trunk: Vec<Bark> = Vec::new();
        let mut last = f32::MAX;
        let ground = (0..GRID).rev().find(|&y| wide(y) > 0.0).unwrap_or(0);
        for y in (0..=ground).rev() {
            let Some((l, r)) = self.crown_row(y) else {
                break;
            };
            let cells = ((l * GRID as f32) as usize).saturating_sub(1)
                ..((r * GRID as f32) as usize + 1).min(GRID);
            let bark: f32 = cells.clone().map(|x| self.cover[y * GRID + x]).sum();
            let middle: f32 = cells
                .map(|x| self.cover[y * GRID + x] * (x as f32 + 0.5))
                .sum();
            // (air between the edges: leaves all at once, stems that part a little more every row)
            if r - l > (1.3 * bark + 1.0) * cell {
                if r - l < 2.0 * last {
                    return Vec::new();
                }
                break;
            }
            if r - l > (0.4 * widest).min(0.2) {
                break;
            }
            last = r - l;
            trunk.push(Bark {
                z: 1.0 - (y as f32 + 0.5) * cell,
                beside: middle / bark * cell - 0.5,
                half: bark * cell * 0.5,
            });
        }
        let mut halves: Vec<f32> = trunk.iter().map(|b| b.half).collect();
        halves.sort_by(f32::total_cmp);
        let usual = halves.get(halves.len() / 2).copied().unwrap_or(0.0);
        // (where it widens the branches begin; at the foot those are its roots)
        if let Some(end) = trunk.iter().skip(3).position(|b| b.half > 1.35 * usual) {
            trunk.truncate(end + 3);
        }
        // (the topmost row has the first leaves in it)
        trunk.pop();
        if trunk.len() < 4 || trunk[0].z > 0.05 {
            return Vec::new();
        }
        for b in &mut trunk {
            b.half = b.half.min(1.5 * usual);
        }
        trunk
    }
}

/// Where the trunk's middle is at a height: between the two cards' own, which stand crosswise.
fn trunk_middle(trunk: &[Bark], z: f32) -> Vec3 {
    let nearest = (trunk.iter()).min_by(|a, b| (a.z - z).abs().total_cmp(&(b.z - z).abs()));
    let beside = nearest.map_or(0.0, |b| b.beside * 0.5);
    Vec3::new(beside, beside, z)
}

/// The tree's mesh, its foot at the origin, one unit wide and high: the crossed cards as the
/// first range and, where the picture shows them, its trunk and tufts as the second.
pub(super) fn tree_mesh_data(shape: &TreeShape) -> MeshData {
    let mut m = MeshData::default();
    let crown = shape.crown();
    // (03_vertex.wgsl `tuft_middle` thins the leaves out where the normal is longer than 1)
    let thin = shape.season == Season::Winter && !crown.is_empty();
    let trunk = shape.trunk();
    let trunk_top = trunk.last().map_or(0.0, |b| b.z + 0.5 / GRID as f32);
    let mut rows = ROWS.to_vec();
    if !trunk.is_empty() {
        rows.extend([trunk_top; 2]);
        rows.sort_by(f32::total_cmp);
    }
    let edges: Vec<_> = (rows.windows(2))
        .map(|z| (z[0] < z[1]).then(|| shape.edges(z[0], z[1])).flatten())
        .collect();
    for across in [Vec3::X, Vec3::Y] {
        let mut below = None;
        for (r, &z) in rows.iter().enumerate() {
            let bands = [r.checked_sub(1), Some(r)];
            let band = |b: Option<usize>| b.and_then(|b| edges.get(b).copied().flatten());
            let Some((left, right)) = bands
                .into_iter()
                .filter_map(band)
                .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
            else {
                below = None;
                continue;
            };
            let base = m.positions.len() as u32;
            let bark = z < trunk_top || (z == trunk_top && rows.get(r + 1) == Some(&z));
            let up = if thin && z > TREE_CARD_PIVOT && !bark {
                1.2
            } else {
                1.0
            };
            for u in [left, 0.5f32.clamp(left, right), right] {
                let at = across * (u - 0.5) + Vec3::Z * z;
                // (xy: the way to the round trunk's middle, where `scene_place` folds the flat
                // one away close by)
                let fold = if bark {
                    trunk_middle(&trunk, z) - at
                } else {
                    Vec3::ZERO
                };
                m.positions.push(at);
                m.normals.push(fold.truncate().extend(up));
                m.uvs.push(Vec2::new(u, 1.0 - z));
            }
            if let Some(b) = below.filter(|_| edges[r - 1].is_some()) {
                for (a, c) in [(b, base), (b + 1, base + 1)] {
                    m.indices.extend([a, a + 1, c + 1, a, c + 1, c]);
                }
            }
            below = Some(base);
        }
    }
    m.ranges.push((0, m.indices.len() as u32, 0));
    // (no face uses these: the tree is left out at the distance of its whole card, as before)
    for corner in [Vec3::new(-0.5, -0.5, 0.0), Vec3::new(0.5, 0.5, 1.0)] {
        m.positions.push(corner);
        m.normals.push(Vec3::Z);
        m.uvs.push(Vec2::ZERO);
    }
    let near = m.indices.len() as u32;
    add_trunk(&mut m, &trunk);
    add_tufts(&mut m, &crown, shape);
    if m.indices.len() as u32 > near {
        m.ranges.push((near, m.indices.len() as u32 - near, 0));
    }
    if shape.season == Season::Fall {
        add_leaves(&mut m, &crown, shape);
    }
    m
}

/// The trunk as a tube. The normals hold how far each vertex stands from the trunk's middle, and
/// 9: 03_vertex.wgsl `scene_uv` lays the picture's bark over the side seen.
fn add_trunk(m: &mut MeshData, trunk: &[Bark]) {
    if trunk.is_empty() {
        return;
    }
    let half_row = 0.5 / GRID as f32;
    let first = m.positions.len() as u32;
    for ring in 0..TRUNK_RINGS {
        let bark = trunk[ring * (trunk.len() - 1) / (TRUNK_RINGS - 1)];
        let z = match ring {
            0 => bark.z - half_row,
            _ if ring == TRUNK_RINGS - 1 => bark.z + half_row,
            _ => bark.z,
        };
        let middle = trunk_middle(trunk, bark.z).with_z(z);
        for k in 0..TRUNK_SIDES {
            let turn = k as f32 / TRUNK_SIDES as f32 * std::f32::consts::TAU;
            let out = Vec2::from_angle(turn) * bark.half;
            m.positions.push(middle + out.extend(0.0));
            m.normals.push(out.extend(9.0));
            m.uvs.push(Vec2::new(0.5 + bark.beside, 1.0 - z));
        }
    }
    let sides = TRUNK_SIDES as u32;
    for ring in 0..TRUNK_RINGS as u32 - 1 {
        for k in 0..sides {
            let (a, b) = (
                first + ring * sides + k,
                first + ring * sides + (k + 1) % sides,
            );
            m.indices.extend([a, b, b + sides, a, b + sides, a + sides]);
        }
    }
}

/// Pieces of the picture set round the trunk. 03_vertex.wgsl `scene_place` turns each to the
/// eye: its vertices all lie in its middle, the normal holds how far each stands from there
/// (x across, y up) and which it is (z: 2 the rim, 3 the middle, 2 more for the second card).
fn add_tufts(m: &mut MeshData, crown: &[(f32, f32, f32)], shape: &TreeShape) {
    let area: f32 = crown.iter().map(|r| r.2 - r.1).sum();
    if area <= 0.0 {
        return;
    }
    let tufts = if shape.season == Season::Winter {
        TUFTS / 2
    } else {
        TUFTS
    };
    for i in 0..tufts {
        let mut left = (i as f32 + 0.5) / tufts as f32 * area;
        let &(z, l, r) = crown
            .iter()
            .find(|r| {
                left -= r.2 - r.1;
                left <= 0.0
            })
            .unwrap_or(&crown[crown.len() - 1]);
        let (middle, reach) = ((l + r) * 0.5, (r - l) * 0.5);
        let size = (0.42 * reach).clamp(0.04, 0.12);
        // (one that hangs out below the crown floats in the air)
        let z = z.max(crown[0].0 + 0.7 * size);
        let turn = i as f32 * 2.399_963;
        let out = Vec3::new(turn.cos(), turn.sin(), 0.0);
        let centre = Vec3::X * (middle - 0.5) + out * (reach - size).max(0.0) + Vec3::Z * z;
        // (from the lit leaves by choice: the photo's shaded side is black all round a tree)
        let (at_u, at_z) = (0..21)
            .map(|k| {
                let u = middle + reach * ((k % 7) as f32 / 3.0 - 1.0) * 0.7;
                let up = z + ((k / 7) as f32 - 1.0) * size;
                let (cover, light) = shape.leaves_round(u, up, size);
                let any = ((i * 13 + k * 7) % 11) as f32 * 0.04;
                (cover.min(0.85) * 1.5 + light.min(1.3) + any, (u, up))
            })
            .fold((0.0, (middle, z)), |a, b| if b.0 > a.0 { b } else { a })
            .1;
        let card = if out.x.abs() > out.y.abs() { 2.0 } else { 0.0 };
        let base = m.positions.len() as u32;
        for k in 0..=TUFT_CORNERS {
            let (at, code) = if k == 0 {
                (Vec2::ZERO, 3.0)
            } else {
                let a = (k as f32 + 0.37 * i as f32) * std::f32::consts::TAU / TUFT_CORNERS as f32;
                let r = size * (0.85 + 0.15 * ((i * 7 + k * 3) % 5) as f32 * 0.5);
                (Vec2::from_angle(a) * r, 2.0)
            };
            m.positions.push(centre);
            m.normals.push(at.extend(code + card));
            m.uvs
                .push(Vec2::new(at_u + at.x, 1.0 - at_z - at.y).clamp(Vec2::ZERO, Vec2::ONE));
        }
        for k in 0..TUFT_CORNERS as u32 {
            let next = (k + 1) % TUFT_CORNERS as u32;
            m.indices.extend([base, base + 1 + k, base + 1 + next]);
        }
    }
}

/// Single leaves out of the crown, which 03_vertex.wgsl `leaf_place` lets fall to the ground:
/// like a tuft's, the vertices lie in one point, where the leaf comes off; the normal holds
/// the corner (metres) and 7.
fn add_leaves(m: &mut MeshData, crown: &[(f32, f32, f32)], shape: &TreeShape) {
    if crown.is_empty() {
        return;
    }
    let first = m.indices.len() as u32;
    for i in 0..LEAVES {
        let (z, l, r) = crown[(i * 2 + 1) * crown.len() / (2 * LEAVES)];
        let (middle, reach) = ((l + r) * 0.5, (r - l) * 0.5);
        let out = Vec2::from_angle(i as f32 * 2.399_963) * reach * 0.8;
        let u = (0..24)
            .map(|k| l + (r - l) * ((k * 7 + i * 5) % 24) as f32 / 23.0)
            .map(|u| (u, shape.leaves_round(u, z, 0.01)))
            .fold((middle, 0.0), |a, (u, (cover, light))| {
                let worth = cover * 2.0 + light.min(1.5);
                if worth > a.1 { (u, worth) } else { a }
            })
            .0;
        let base = m.positions.len() as u32;
        for corner in [Vec2::X, Vec2::Y * 0.6, -Vec2::X, -Vec2::Y * 0.6] {
            m.positions.push(out.extend(z));
            m.normals.push((corner * 0.1).extend(7.0));
            m.uvs.push(Vec2::new(u, 1.0 - z) + corner * 0.004);
        }
        m.indices
            .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    m.ranges.push((first, m.indices.len() as u32 - first, 0));
}

impl World {
    /// The shape of a tree's picture, read once per file.
    pub(super) fn tree_shape(
        &self,
        path: &Path,
        images: &HashMap<PathBuf, Arc<TextureData>>,
    ) -> Option<Arc<TreeShape>> {
        if let Some(s) = self.tree_shapes.lock().get(path) {
            return Some(s.clone());
        }
        let mut shape = match images.get(path) {
            Some(t) => TreeShape::of(t),
            None => TreeShape::of(&omsi_texture::gpu::load_gpu(path).ok()?.0),
        };
        shape.season = Season::of(path);
        let shape = Arc::new(shape);
        (self.tree_shapes.lock()).insert(path.to_path_buf(), shape.clone());
        Some(shape)
    }

    /// The shapes of a batch's trees, worked out here rather than on the thread that draws.
    pub(super) fn prepare_tree_shapes(
        &self,
        prepared: &[Prepared],
        images: &HashMap<PathBuf, Arc<TextureData>>,
    ) {
        let mut seen = hashbrown::HashSet::new();
        let mut paths: Vec<PathBuf> = Vec::new();
        for (ot, texture, ..) in prepared.iter().flat_map(|p| &p.trees) {
            if !seen.insert(texture.to_ascii_lowercase()) {
                continue;
            }
            let dirs = self.object_texture_dirs(ot);
            let dirs: Vec<&Path> = dirs.iter().map(|d| d.as_path()).collect();
            paths.extend(omsi_texture::find_texture(texture, &dirs));
        }
        paths.par_iter().for_each(|path| {
            self.tree_shape(path, images);
        });
    }
}

/// The mesh of a tree's picture on the GPU; its trunk and tufts are drawn only close by.
pub(super) fn add_tree_mesh(renderer: &Renderer, scene: &mut Scene, shape: &TreeShape) -> MeshId {
    let mesh = renderer.add_mesh(scene, &tree_mesh_data(shape));
    renderer.set_near_ranges(scene, mesh, 1, TUFT_REACH);
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A trunk with a round crown on it.
    fn picture(leaf: impl Fn(f32, f32) -> bool) -> TextureData {
        painted(leaf, |_, _| [40, 90, 30])
    }

    fn painted(
        leaf: impl Fn(f32, f32) -> bool,
        colour: impl Fn(f32, f32) -> [u8; 3],
    ) -> TextureData {
        let n = 128;
        let mut rgba = Vec::new();
        for y in 0..n {
            for x in 0..n {
                let (u, z) = (
                    (x as f32 + 0.5) / n as f32,
                    1.0 - (y as f32 + 0.5) / n as f32,
                );
                rgba.extend(colour(u, z));
                rgba.push(if leaf(u, z) { 255 } else { 0 });
            }
        }
        TextureData::from_image(Image {
            width: n,
            height: n,
            rgba,
            has_alpha: true,
        })
    }

    fn tree(u: f32, z: f32) -> bool {
        (u - 0.5).hypot(z - 0.65) < 0.3 || ((u - 0.5).abs() < 0.03 && z < 0.5)
    }

    #[test]
    fn the_cards_cover_the_whole_picture_once() {
        let m = tree_mesh_data(&TreeShape::of(&picture(tree)));
        let (first, count, _) = m.ranges[0];
        let faces: Vec<[Vec2; 3]> = m.indices[first as usize..(first + count) as usize]
            .chunks_exact(3)
            .map(|t| [0, 1, 2].map(|k| m.uvs[t[k] as usize]))
            .collect();
        let inside = |p: Vec2, t: &[Vec2; 3]| {
            let s = [0, 1, 2].map(|k| (t[(k + 1) % 3] - t[k]).perp_dot(p - t[k]));
            s.iter().all(|v| *v > 0.0) || s.iter().all(|v| *v < 0.0)
        };
        for y in 0..50 {
            for x in 0..50 {
                let p = Vec2::new(x as f32 + 0.513, y as f32 + 0.487) / 50.0;
                let hits = faces.iter().filter(|t| inside(p, t)).count();
                if tree(p.x, 1.0 - p.y) {
                    assert_eq!(hits, 2, "one face of each card at {p}");
                }
                assert!(hits <= 2, "drawn twice at {p}");
            }
        }
        let area: f32 = faces
            .iter()
            .map(|t| (t[1] - t[0]).perp_dot(t[2] - t[0]).abs() * 0.5)
            .sum();
        assert!(area < 1.2, "the empty sides are cut away: {area}");
    }

    #[test]
    fn only_a_crown_in_leaf_gets_tufts() {
        let tufts = |t: &TextureData| tufts(&tree_mesh_data(&TreeShape::of(t)));
        assert_eq!(tufts(&picture(tree)), TUFTS);
        let bare = |u: f32, z: f32| tree(u, z) && (u * 40.0).fract() < 0.2;
        assert_eq!(tufts(&picture(bare)), 0);
        assert_eq!(tufts(&picture(|_, z| z < 0.2)), 0);
    }

    fn tufts(m: &MeshData) -> usize {
        (m.normals.iter())
            .filter(|n| n.z == 3.0 || n.z == 5.0)
            .count()
    }

    #[test]
    fn a_trunk_is_round_and_the_flat_one_folds_into_it() {
        let leaning = |u: f32, z: f32| {
            (u - 0.5).hypot(z - 0.65) < 0.3 || ((u - 0.54).abs() < 0.03 && z < 0.5)
        };
        let m = &tree_mesh_data(&TreeShape::of(&picture(leaning)));
        let of = |code: f32| (0..m.normals.len()).filter(move |&i| m.normals[i].z == code);
        assert_eq!(of(9.0).count(), TRUNK_RINGS * TRUNK_SIDES);
        for i in of(9.0).filter(|&i| m.positions[i].z < 0.3) {
            let middle = m.positions[i].truncate() - m.normals[i].truncate();
            assert!((middle - Vec2::splat(0.02)).length() < 0.004, "{middle}");
            assert!(
                (m.uvs[i].x - 0.54).abs() < 0.03,
                "off the bark: {}",
                m.uvs[i]
            );
        }
        let low = of(1.0).filter(|&i| m.positions[i].z < 0.3 && m.uvs[i] != Vec2::ZERO);
        for i in low {
            let folded = m.positions[i].truncate() + m.normals[i].truncate();
            assert!((folded - Vec2::splat(0.02)).length() < 0.004, "{folded}");
        }
        let staked =
            |u: f32, z: f32| tree(u, z) || (z < 0.25 && ((u - 0.5).abs() - 0.09).abs() < 0.01);
        assert!(TreeShape::of(&picture(staked)).trunk().is_empty());
        let stems =
            |u: f32, z: f32| tree(u, z) || ((u - 0.5).abs() - 0.3 * z).abs() < 0.02 && z < 0.5;
        assert!(TreeShape::of(&picture(stems)).trunk().is_empty());
    }

    #[test]
    fn a_tree_follows_the_season_of_its_picture() {
        let of = |leaf: &dyn Fn(f32, f32) -> bool, path: &str| {
            let mut shape = TreeShape::of(&picture(leaf));
            shape.season = Season::of(Path::new(path));
            tree_mesh_data(&shape)
        };
        let thinned = |m: &MeshData| m.normals.iter().any(|n| n.z == 1.2);
        assert_eq!(of(&tree, "Texture/oak.tga").ranges.len(), 2);
        assert_eq!(
            of(&tree, "Texture/Fall/oak.dds").ranges.len(),
            3,
            "it loses leaves"
        );
        let winter = of(&tree, "Texture/winter/oak.tga");
        assert!(winter.ranges.len() == 2 && thinned(&winter));
        assert!(!thinned(&of(&tree, "Texture/WinterSnow/fir.tga")));
        let branches = |u: f32, z: f32| tree(u, z) && ((u + z) * 20.0).fract() < 0.6;
        assert_eq!(tufts(&of(&branches, "Texture/oak.tga")), TUFTS);
        assert_eq!(tufts(&of(&branches, "Texture/Winter/oak.tga")), 0);
    }

    #[test]
    fn no_tuft_is_cut_out_of_the_trunk() {
        let trunk = |u: f32| (u - 0.5).abs() < 0.06;
        let pine = painted(tree, |u, _| {
            if trunk(u) {
                [150, 90, 60]
            } else {
                [40, 90, 30]
            }
        });
        let m = tree_mesh_data(&TreeShape::of(&pine));
        let middles: Vec<f32> = (m.normals.iter().zip(&m.uvs))
            .filter(|(n, _)| n.z == 3.0 || n.z == 5.0)
            .map(|(_, uv)| uv.x)
            .collect();
        let on_bark = middles.iter().filter(|u| trunk(**u)).count();
        assert!(
            on_bark * 10 <= middles.len(),
            "{on_bark} of {}",
            middles.len()
        );
    }

    #[test]
    fn grass_gets_no_tufts_and_a_bush_does() {
        let tufts = |t: &TextureData| tufts(&tree_mesh_data(&TreeShape::of(t)));
        let bush = |u: f32, z: f32| (u - 0.5).hypot(z - 0.3) < 0.4;
        assert_eq!(tufts(&picture(bush)), TUFTS);
        let grass = |u: f32, z: f32| bush(u, z) && (u * 40.0).fract() < 0.7;
        assert_eq!(tufts(&picture(grass)), 0);
    }

    #[test]
    fn a_young_trees_stakes_are_no_crown() {
        let staked =
            |u: f32, z: f32| tree(u, z) || (z < 0.25 && ((u - 0.5).abs() - 0.2).abs() < 0.03);
        let crown = TreeShape::of(&picture(staked)).crown();
        assert!(crown[0].0 > 0.3, "{:?}", crown[0]);
    }

    #[test]
    fn a_picture_with_nothing_on_it_draws_nothing() {
        let m = tree_mesh_data(&TreeShape::of(&picture(|_, _| false)));
        assert!(m.indices.is_empty());
    }
}
