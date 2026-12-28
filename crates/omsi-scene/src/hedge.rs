//! Shrubs and hedges are flat pictures standing upright: close by, tufts cut from the picture
//! stand out on both of its sides, as they do round a tree's crown (`tree_shape`).
use super::*;
use crate::terrain_paint::vegetation_give_of;
use crate::tree_shape::TreeShape;
use crate::vehicle_materials::material_alpha;
use glam::{Vec2, Vec3};

/// How far off a hedge shows its tufts, in metres (03_vertex.wgsl `HEDGE_REACH`).
const HEDGE_REACH: f32 = 22.0;
/// Taller plants are trees or a forest's backdrop.
const TALLEST: f32 = 4.5;
const MOST_TUFTS: usize = 200;
const CORNERS: usize = 6;
/// A tuft shows this much more of the picture than its own size, or its leaves are huge.
const FINER: f32 = 1.5;

/// One upright face of a plant, with how its picture runs along and up it (per metre).
struct Card {
    corners: [Vec3; 3],
    uvs: [Vec2; 3],
    out: Vec3,
    along: Vec2,
    up: Vec2,
    area: f32,
}

impl Card {
    fn of(corners: [Vec3; 3], uvs: [Vec2; 3]) -> Option<Card> {
        let (a, b) = (corners[1] - corners[0], corners[2] - corners[0]);
        let cross = a.cross(b);
        let area = cross.length() * 0.5;
        if area < 0.05 || cross.z.abs() > 0.4 * area {
            return None;
        }
        let out = cross.with_z(0.0).normalize();
        let side = Vec3::new(-out.y, out.x, 0.0);
        let (a, b) = (Vec2::new(a.dot(side), a.z), Vec2::new(b.dot(side), b.z));
        let turn = a.perp_dot(b);
        let (ua, ub) = (uvs[1] - uvs[0], uvs[2] - uvs[0]);
        Some(Card {
            corners,
            uvs,
            out,
            along: (ua * b.y - ub * a.y) / turn,
            up: (ub * a.x - ua * b.x) / turn,
            area,
        })
    }
}

/// The upright faces of a slot, each once (a plant's are there once per side).
fn cards(mesh: &MeshData, slot: u32) -> Vec<Card> {
    let mut seen = hashbrown::HashSet::new();
    let mut cards = Vec::new();
    for &(first, count, _) in mesh.ranges.iter().filter(|r| r.2 == slot) {
        let faces = mesh.indices.get(first as usize..(first + count) as usize);
        for t in faces.unwrap_or(&[]).chunks_exact(3) {
            let [a, b, c] = [0, 1, 2].map(|k| t[k] as usize);
            let mut key = [a, b, c].map(|i| mesh.positions[i].to_array().map(f32::to_bits));
            key.sort_unstable();
            if seen.insert(key) {
                cards.extend(Card::of(
                    [a, b, c].map(|i| mesh.positions[i]),
                    [a, b, c].map(|i| mesh.uvs[i]),
                ));
            }
        }
    }
    cards
}

fn add_tufts(mesh: &mut MeshData, slot: u32, shape: &TreeShape) {
    let cards = cards(mesh, slot);
    let (lo, hi) = (cards.iter().flat_map(|c| c.corners))
        .fold((f32::MAX, f32::MIN), |(lo, hi), p| {
            (lo.min(p.z), hi.max(p.z))
        });
    let height = hi - lo;
    if !(height > 0.4) {
        return;
    }
    let size = (0.17 * height).clamp(0.12, 0.5);
    let area: f32 = cards.iter().map(|c| c.area).sum();
    let share = (area / (0.9 * size * size)).min(MOST_TUFTS as f32) / area;
    let first = mesh.indices.len() as u32;
    let mut owed = 0.0;
    let mut i = 0usize;
    for card in &cards {
        owed += card.area * share;
        let (low, high) = (card.uvs.iter()).fold((Vec2::MAX, Vec2::MIN), |(l, h), uv| {
            (l.min(*uv), h.max(*uv))
        });
        while owed >= 1.0 {
            owed -= 1.0;
            i += 1;
            let (mut a, mut b) = (
                (i as f32 * 0.754_877_7).fract(),
                (i as f32 * 0.569_840_3).fract(),
            );
            if a + b > 1.0 {
                (a, b) = (1.0 - a, 1.0 - b);
            }
            let on = |v: [Vec3; 3]| v[0] + (v[1] - v[0]) * a + (v[2] - v[0]) * b;
            let at = on(card.corners);
            let uv = on(card.uvs.map(|u| u.extend(0.0))).truncate();
            // (a picture may run on past its edge: only the part inside counts)
            let inside = uv - uv.floor();
            if shape.leaves_round(inside.x, 1.0 - inside.y, 0.04).0 < 0.6 {
                continue;
            }
            // (a hedge is widest at its foot, and never wider than its crosswise cards)
            let bulge = 1.0 - 0.7 * (at.z - lo) / height;
            let side = if i % 2 == 0 { bulge } else { -bulge };
            let centre =
                (at + card.out * (side * size)).max(Vec3::new(f32::MIN, f32::MIN, lo + 0.7 * size));
            // (cut from wholly inside the picture: past its edge the last row is drawn out in streaks)
            let reach = (card.along.abs() + card.up.abs()) * (1.15 * size * FINER);
            let uv = if (low + reach).cmplt(high - reach).all() {
                uv.clamp(low + reach, high - reach)
            } else {
                uv
            };
            let base = mesh.positions.len() as u32;
            for k in 0..=CORNERS {
                let (corner, code) = if k == 0 {
                    (Vec2::ZERO, 3.0)
                } else {
                    let turn =
                        (k as f32 + 0.37 * i as f32) * std::f32::consts::TAU / CORNERS as f32;
                    let r = size * (0.85 + 0.075 * ((i * 7 + k * 3) % 5) as f32);
                    (Vec2::from_angle(turn) * r, 2.0)
                };
                mesh.positions.push(centre);
                mesh.normals.push(corner.extend(code));
                let shown = uv + (card.along * corner.x + card.up * corner.y) * FINER;
                mesh.uvs.push(shown.clamp(low, high));
            }
            for k in 0..CORNERS as u32 {
                let next = (k + 1) % CORNERS as u32;
                mesh.indices.extend([base, base + 1 + next, base + 1 + k]);
            }
        }
    }
    let added = mesh.indices.len() as u32 - first;
    if added > 0 {
        mesh.ranges.push((first, added, slot));
    }
}

/// Whether a slot's picture also shows on tufts (`hedge_mesh`).
pub(super) fn has_tufts(mesh: &MeshData, slot: u32) -> bool {
    let near = mesh.ranges.iter().rev().find(|r| r.2 == slot);
    near.and_then(|r| mesh.indices.get(r.0 as usize))
        .is_some_and(|&i| mesh.normals[i as usize].z == 3.0)
}

pub(super) fn set_near(renderer: &Renderer, scene: &mut Scene, mesh: MeshId, plain: usize) {
    renderer.set_near_ranges(scene, mesh, plain, HEDGE_REACH);
}

impl World {
    /// A shrub's or hedge's mesh with its tufts, as ranges after its own; none for anything else.
    pub(super) fn hedge_mesh(
        &self,
        ot: &ObjectType,
        mesh: &MeshData,
        materials: &[omsi_o3d::Material],
        overrides: &[MaterialDef],
        dirs: &[PathBuf],
        images: &HashMap<PathBuf, Arc<TextureData>>,
    ) -> Option<MeshData> {
        vegetation_give_of(&ot.sco)?;
        let heights = || (ot.meshes.iter()).flat_map(|(m, _, _)| m.positions.iter().map(|p| p.z));
        if heights().fold(f32::MIN, f32::max) - heights().fold(f32::MAX, f32::min) > TALLEST {
            return None;
        }
        let own: Vec<MaterialDef> = overrides.iter().filter(|o| !o.item).cloned().collect();
        let dirs: Vec<&Path> = dirs.iter().map(|d| d.as_path()).collect();
        let mut tufted = mesh.clone();
        for (slot, m) in materials.iter().enumerate() {
            if material_alpha(materials, slot, &own) != AlphaMode::Test {
                continue;
            }
            let shape = omsi_texture::find_texture(&m.texture, &dirs)
                .and_then(|path| self.tree_shape(&path, images));
            if let Some(shape) = shape {
                add_tufts(&mut tufted, slot as u32, &shape);
            }
        }
        (tufted.ranges.len() > mesh.ranges.len()).then_some(tufted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A card as OMSI's shrubs are made: upright, there once per side.
    fn card(long: f32, high: f32) -> MeshData {
        let half = long * 0.5;
        MeshData {
            positions: vec![
                Vec3::new(-half, 0.0, 0.0),
                Vec3::new(half, 0.0, 0.0),
                Vec3::new(half, 0.0, high),
                Vec3::new(-half, 0.0, high),
            ],
            normals: vec![Vec3::Z; 4],
            uvs: vec![
                Vec2::ZERO,
                Vec2::X,
                Vec2::new(1.0, -1.0),
                Vec2::new(0.0, -1.0),
            ],
            indices: vec![0, 1, 2, 0, 2, 3, 0, 2, 1, 0, 3, 2],
            ranges: vec![(0, 12, 1)],
            one_sided: true,
        }
    }

    #[test]
    fn a_hedge_gets_tufts_on_both_sides_and_mown_grass_none() {
        let mut m = card(20.0, 3.0);
        add_tufts(&mut m, 1, &TreeShape::whole());
        assert_eq!(m.ranges.len(), 2);
        assert!(has_tufts(&m, 1));
        let tufts: Vec<usize> = (4..m.normals.len())
            .filter(|&i| m.normals[i].z == 3.0)
            .collect();
        let front = tufts.iter().filter(|&&i| m.positions[i].y > 0.0).count();
        assert!(
            tufts.len() > 100 && tufts.len() <= MOST_TUFTS,
            "{}",
            tufts.len()
        );
        assert!(
            front * 5 > tufts.len() * 2 && front * 5 < tufts.len() * 3,
            "{front}"
        );
        for &i in &tufts {
            let p = m.positions[i];
            assert!(p.y.abs() < 0.55, "too far into the road: {p}");
            let own = Vec2::new(p.x / 20.0 + 0.5, -p.z / 3.0);
            assert!(
                (m.uvs[i] - own).abs().cmplt(Vec2::new(0.05, 0.3)).all(),
                "another place's leaves"
            );
        }
        let mut mown = card(20.0, 0.3);
        add_tufts(&mut mown, 1, &TreeShape::whole());
        assert!(mown.ranges.len() == 1 && !has_tufts(&mown, 1));
    }

    #[test]
    fn a_tuft_shows_the_picture_upright() {
        let mut m = card(20.0, 3.0);
        add_tufts(&mut m, 1, &TreeShape::whole());
        let middle = (4..m.normals.len()).find(|&i| {
            m.normals[i].z == 3.0
                && m.positions[i].x.abs() < 5.0
                && (m.positions[i].z - 1.5).abs() < 0.5
        });
        let middle = middle.unwrap();
        for k in middle + 1..=middle + CORNERS {
            let (corner, shown) = (m.normals[k], m.uvs[k] - m.uvs[middle]);
            assert!(
                (shown.y + corner.y * FINER / 3.0).abs() < 1e-4,
                "{corner} {shown}"
            );
            assert!((shown.x.abs() - corner.x.abs() * FINER / 20.0).abs() < 1e-4);
        }
    }
}
