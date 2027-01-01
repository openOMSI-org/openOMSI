//! Fallen leaves: what lies under the autumn trees of a tile, gathered along the road edges.
use super::*;
use glam::{Vec2, Vec3};

const PATCHES_PER_TILE: usize = 6000;
/// Side of the square whose patches are drawn together (m).
const CELL: f32 = 25.0;
/// How far from such a square its leaves are drawn (m).
const REACH: f32 = 60.0;
/// Above the surface, so that it does not show through (m).
const LIFT: f32 = 0.015;
/// A step up of this much ends a road: its kerb (m).
const KERB: f32 = 0.05;
const STRIDE: f32 = 0.2;
const SPOT_CELL: f32 = 2.0;
/// What is no taller is a bush or a hedge (m).
const LOWEST_TREE: f32 = 3.0;
const TEXELS: usize = 512;
/// A patch without the empty corners of its picture, counter-clockwise.
const OCTAGON: [(f32, f32); 8] = {
    const A: f32 = std::f32::consts::SQRT_2 - 1.0;
    [
        (-A, -1.0),
        (A, -1.0),
        (1.0, -A),
        (1.0, A),
        (A, 1.0),
        (-A, 1.0),
        (-1.0, A),
        (-1.0, -A),
    ]
};

pub(super) struct Litter {
    meshes: Mutex<Vec<(DVec3, MeshData)>>,
    spots: hashbrown::HashMap<(i32, i32), Vec<Vec2>>,
}

#[derive(Clone, Copy)]
struct Patch {
    at: Vec2,
    half: f32,
    turn: f32,
    heap: bool,
}

/// Where a tree stands and how big it is.
#[derive(Clone, Copy)]
struct Tree {
    foot: Vec3,
    height: f32,
    width: f32,
}

struct Dice(u32);

impl Dice {
    fn of(at: Vec3) -> Dice {
        let seed = (at.x * 64.0) as i32 as u32 ^ ((at.y * 64.0) as i32 as u32).rotate_left(16);
        Dice(seed.wrapping_mul(0x9E37_79B9) | 1)
    }

    fn roll(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }
}

fn spot_cell(at: Vec2) -> (i32, i32) {
    let c = (at / SPOT_CELL).floor();
    (c.x as i32, c.y as i32)
}

/// Where a leaf that came down at `at` stays. Off a road it lies as it fell; on one the wind
/// and the traffic push it towards its tree, into a heap at the kerb or the road's end.
fn settle(
    at: Vec2,
    tree: Vec2,
    dice: &mut Dice,
    ground: &impl Fn(Vec2) -> Option<(f32, bool)>,
) -> Option<(Vec2, bool)> {
    let (mut z, road) = ground(at)?;
    if !road {
        return Some((at, dice.roll() < 0.1));
    }
    let way = (tree - at).normalize_or_zero();
    let steps = ((tree - at).length() / STRIDE) as usize;
    let stays = dice.roll();
    for k in 1..=steps {
        let next = at + way * (k as f32 * STRIDE);
        let (up, road) = ground(next)?;
        let kerb = road && up - z > KERB;
        if kerb || !road {
            let gathered = next - way * (0.3 + 0.3 * dice.roll());
            return (stays < 0.9).then_some((gathered, true));
        }
        z = up;
    }
    (stays < 0.5).then_some((at, false))
}

fn strew(trees: &[Tree], side: f32, ground: impl Fn(Vec2) -> Option<(f32, bool)>) -> Vec<Patch> {
    let much = |t: &Tree| (t.height * 2.5).clamp(8.0, 36.0) * (0.4 + 1.2 * Dice::of(t.foot).roll());
    let share = (PATCHES_PER_TILE as f32 / trees.iter().map(much).sum::<f32>()).min(1.0);
    let mut out = Vec::new();
    for t in trees {
        let foot = t.foot.truncate();
        let mut dice = Dice::of(t.foot);
        let count = (much(t) * share) as usize;
        let reach = t.width * 0.5 + 1.5;
        for _ in 0..count {
            let way = Vec2::from_angle(dice.roll() * std::f32::consts::TAU);
            let fell = foot + way * (0.3 + reach * dice.roll().powf(0.7));
            let Some((at, heap)) = settle(fell, foot, &mut dice, &ground) else {
                continue;
            };
            let here = ground(at).map(|g| g.1);
            let over_edge = [Vec2::X, Vec2::Y, -Vec2::X, -Vec2::Y]
                .iter()
                .any(|way| ground(at + *way).map(|g| g.1) != here);
            let half = if heap || over_edge { 0.3 } else { 0.52 } * (1.0 + dice.roll());
            if at.min_element() < half || at.max_element() > side - half {
                continue;
            }
            out.push(Patch {
                at,
                half,
                turn: dice.roll() * std::f32::consts::TAU,
                heap,
            });
        }
    }
    out
}

/// Where the camera stands to see the leaves of the square round `middle` (x0, y0, x1, y1).
fn seen_from(middle: DVec3) -> [f64; 4] {
    let far = (CELL * 0.5 + REACH) as f64;
    [
        middle.x - far,
        middle.y - far,
        middle.x + far,
        middle.y + far,
    ]
}

fn patch_meshes(
    patches: &[Patch],
    ground: impl Fn(Vec2) -> Option<(f32, bool)>,
) -> Vec<(Vec3, MeshData)> {
    let mut cells: std::collections::BTreeMap<(i32, i32), (Vec3, MeshData)> = Default::default();
    for p in patches {
        let Some((z, _)) = ground(p.at) else { continue };
        let c = (p.at / CELL).floor();
        let (origin, m) = cells.entry((c.x as i32, c.y as i32)).or_insert_with(|| {
            let middle = (c + 0.5) * CELL;
            (middle.extend(z), MeshData::default())
        });
        let base = m.positions.len() as u32;
        let along = Vec2::from_angle(p.turn) * p.half;
        for (x, y) in OCTAGON {
            let at = p.at + along * x + along.perp() * y;
            let up = ground(at).map_or(z, |g| g.0.clamp(z - 0.15, z + 0.15));
            m.positions.push(at.extend(up + LIFT) - *origin);
            m.normals.push(Vec3::Z);
            let side = if p.heap { 0.5 } else { 0.0 };
            m.uvs
                .push(Vec2::new(side + (x + 1.0) * 0.25, (y + 1.0) * 0.5));
        }
        for i in 1..OCTAGON.len() as u32 - 1 {
            m.indices.extend([base, base + i, base + i + 1]);
        }
    }
    cells
        .into_values()
        .map(|(origin, mut m)| {
            m.ranges = vec![(0, m.indices.len() as u32, 0)];
            (origin, m)
        })
        .collect()
}

/// Leaves seen from above: scattered ones on the left, a heap on the right.
fn leaves_picture() -> omsi_texture::Image {
    let mut rgba = [118u8, 74, 38, 0].repeat(2 * TEXELS * TEXELS);
    let mut dice = Dice(0x5EED_1EAF);
    for i in 0..430 {
        let heap = i >= 290;
        let angle = i as f32 * 2.399_963;
        let (left, far, length) = if heap {
            let uneven = 0.75 + 0.25 * (3.0 * angle).sin();
            (1.5, 0.42 * uneven * dice.roll(), 0.05)
        } else {
            (0.5, 0.47 * dice.roll().powf(0.85), 0.021)
        };
        let middle = (Vec2::from_angle(angle) * far + Vec2::new(left, 0.5)) * TEXELS as f32;
        let length = TEXELS as f32 * length * (0.8 + 0.5 * dice.roll());
        draw_leaf(&mut rgba, middle, length, &mut dice);
    }
    omsi_texture::Image {
        width: 2 * TEXELS as u32,
        height: TEXELS as u32,
        rgba,
        has_alpha: true,
    }
}

fn draw_leaf(rgba: &mut [u8], middle: Vec2, length: f32, dice: &mut Dice) {
    const TONES: [[f32; 3]; 5] = [
        [176.0, 124.0, 38.0],
        [150.0, 84.0, 30.0],
        [118.0, 74.0, 38.0],
        [194.0, 152.0, 58.0],
        [134.0, 58.0, 28.0],
    ];
    let wide = 0.45 + 0.2 * dice.roll();
    let way = Vec2::from_angle(dice.roll() * std::f32::consts::TAU);
    let tone = TONES[(dice.roll() * TONES.len() as f32) as usize % TONES.len()];
    let light = 0.75 + 0.4 * dice.roll();
    let (lo, hi) = (middle - length, middle + length);
    for y in lo.y.max(0.0) as usize..(hi.y as usize + 1).min(TEXELS) {
        for x in lo.x.max(0.0) as usize..(hi.x as usize + 1).min(2 * TEXELS) {
            let off = Vec2::new(x as f32, y as f32) + 0.5 - middle;
            let (along, across) = (off.dot(way) / length, off.dot(way.perp()) / length);
            let edge = wide * (1.0 - along * along) * (1.0 - 0.35 * along);
            if along.abs() >= 1.0 || across.abs() >= edge {
                continue;
            }
            let vein = if across.abs() < 0.05 { 0.8 } else { 1.0 };
            let shade = light * vein * (1.0 - 0.25 * (across / edge).powi(2));
            let texel = &mut rgba[(y * 2 * TEXELS + x) * 4..][..4];
            for (to, from) in texel.iter_mut().zip(tone) {
                *to = (from * shade).min(255.0) as u8;
            }
            texel[3] = 255;
        }
    }
}

/// The trees of a plant's 3D model, in its own frame: one, or a row along its longer side.
fn model_trees(ot: &ObjectType) -> Vec<Tree> {
    let points = || ot.meshes.iter().flat_map(|m| &m.0.positions);
    let lo = points().fold(Vec3::MAX, |a, p| a.min(*p));
    let hi = points().fold(Vec3::MIN, |a, p| a.max(*p));
    let size = hi - lo;
    if !size.is_finite() || size.z <= LOWEST_TREE || size.max_element() > 200.0 {
        return Vec::new();
    }
    let (width, long) = (size.x.min(size.y), size.x.max(size.y));
    let row = if size.x > size.y { Vec3::X } else { Vec3::Y };
    let n = (long / width.max(1.0)).round().clamp(1.0, 12.0) as usize;
    let middle = ((lo + hi) * 0.5).with_z(0.0);
    (0..n)
        .map(|k| Tree {
            foot: middle + row * (long * ((k as f32 + 0.5) / n as f32 - 0.5)),
            height: size.z,
            width: long / n as f32,
        })
        .collect()
}

pub(super) fn is_fall() -> bool {
    omsi_texture::season_folder().is_some_and(|s| s.eq_ignore_ascii_case("fall"))
}

pub(super) fn leaves_material(renderer: &Renderer, scene: &mut Scene) -> MaterialId {
    let picture = renderer.add_texture(scene, &leaves_picture(), true);
    renderer.add_material_night(
        scene,
        Some(picture),
        AlphaMode::Blend,
        [1.0; 4],
        false,
        None,
        None,
    )
}

impl World {
    fn shows_autumn(&self, ot: &ObjectType, texture: &str) -> bool {
        let dirs = self.object_texture_dirs(ot);
        let dirs: Vec<&Path> = dirs.iter().map(|d| d.as_path()).collect();
        omsi_texture::find_texture(texture, &dirs)
            .is_some_and(|path| crate::tree_shape::drops_leaves(&path))
    }

    /// The trees of a tile that lose their leaves, in its frame.
    fn autumn_trees(&self, p: &Prepared) -> Vec<Tree> {
        let mut cards: hashbrown::HashMap<&str, bool> = Default::default();
        let mut trees: Vec<Tree> = (p.trees.iter())
            .filter(|t| t.3 > LOWEST_TREE as f64)
            .filter(|(ot, texture, ..)| {
                *cards
                    .entry(texture)
                    .or_insert_with(|| self.shows_autumn(ot, texture))
            })
            .map(|(_, _, pos, height, width, _)| Tree {
                foot: (*pos - p.origin).as_vec3(),
                height: *height as f32,
                width: *width as f32,
            })
            .collect();
        let mut models: hashbrown::HashMap<*const ObjectType, Vec<Tree>> = Default::default();
        for o in &p.objects {
            let own = models.entry(Arc::as_ptr(&o.ot)).or_insert_with(|| {
                let autumn = vegetation_give_of(&o.ot.sco).is_some()
                    && (o.ot.meshes.iter())
                        .flat_map(|m| &m.1)
                        .any(|m| self.shows_autumn(&o.ot, &m.texture));
                if autumn {
                    model_trees(&o.ot)
                } else {
                    Vec::new()
                }
            });
            let at = (o.pos - p.origin).as_vec3();
            trees.extend(own.iter().map(|t| Tree {
                foot: at + o.xf.transform_vector3(t.foot),
                ..*t
            }));
        }
        trees
    }

    /// Strew the leaves of a tile whose surfaces are known.
    pub(super) fn strew_leaves(&self, p: &Prepared, ts: &TileSurface) {
        let key = (p.tx, p.ty);
        self.litter.lock().remove(&key);
        if !is_fall() || !self.settings.fallen_leaves() {
            return;
        }
        let trees = self.autumn_trees(p);
        if trees.is_empty() {
            return;
        }
        let terrain = self.data.peek().ground.terrains.get(&key).cloned();
        let low = trees.iter().map(|t| t.foot.z).fold(f32::MAX, f32::min);
        let high = trees.iter().map(|t| t.foot.z).fold(f32::MIN, f32::max);
        let ground = |at: Vec2| {
            let earth = terrain.as_ref().map(|t| t.sample(at.x, at.y));
            // (under a bridge: the road the ground is at, not the one overhead)
            let top = earth.unwrap_or(high).max(low) + 1.5;
            match (ts.drive.surface_at(at.x, at.y, top), earth) {
                (Some((z, _)), Some(e)) if e > z + 0.03 => Some((e, false)),
                (Some((z, _)), _) => Some((z, true)),
                (None, e) => e.map(|e| (e, false)),
            }
        };
        let patches = strew(&trees, tile_size() as f32, ground);
        let mut spots: hashbrown::HashMap<(i32, i32), Vec<Vec2>> = Default::default();
        for patch in &patches {
            spots.entry(spot_cell(patch.at)).or_default().push(patch.at);
        }
        let meshes = patch_meshes(&patches, ground)
            .into_iter()
            .map(|(origin, m)| (p.origin + origin.as_dvec3(), m))
            .collect();
        let litter = Litter {
            meshes: Mutex::new(meshes),
            spots,
        };
        self.litter.lock().insert(key, Arc::new(litter));
    }

    pub(super) fn place_leaves(
        &self,
        renderer: &Renderer,
        scene: &mut Scene,
        gpu: &mut GpuCache,
        tg: &mut TileGpu,
        key: (i32, i32),
    ) {
        let Some(litter) = self.litter.lock().get(&key).cloned() else {
            return;
        };
        let Some(material) = gpu.ground.as_ref().and_then(|g| g.leaves_mat) else {
            return;
        };
        if omsi_render::no_device(&renderer.device) {
            return;
        }
        let meshes = std::mem::take(&mut *litter.meshes.lock());
        for (origin, mesh) in meshes {
            let id = gpu.add_mesh(renderer, scene, &mesh);
            tg.meshes.push(id);
            let new =
                renderer.add_surface_instance(scene, id, origin, Mat4::IDENTITY, vec![material]);
            let i = gpu.instance(renderer, scene, new);
            scene.instances[i].render_phase = RenderPhase::BeforeNormal;
            scene.instances[i].decal = true;
            renderer.set_near_only(scene, i, Some(seen_from(origin)));
            tg.instances.push(i);
        }
    }

    pub fn has_leaves(&self) -> bool {
        !self.litter.lock().is_empty()
    }

    /// Whether fallen leaves lie within a tyre's width of a point.
    pub fn leaves_at(&self, x: f64, y: f64) -> bool {
        let key = tile_key(x, y);
        let Some(litter) = self.litter.lock().get(&key).cloned() else {
            return false;
        };
        let at = DVec2::new(
            x - key.0 as f64 * tile_size(),
            y - key.1 as f64 * tile_size(),
        )
        .as_vec2();
        let (cx, cy) = spot_cell(at);
        (-1..=1)
            .flat_map(|dx| (-1..=1).map(move |dy| (cx + dx, cy + dy)))
            .filter_map(|c| litter.spots.get(&c))
            .flatten()
            .any(|s| s.distance_squared(at) < 0.8 * 0.8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TREE: Tree = Tree {
        foot: Vec3::new(50.0, 50.0, 0.12),
        height: 12.0,
        width: 9.0,
    };

    /// A street along y up to x = 48, its kerb, and the verge the tree stands on.
    fn street(at: Vec2) -> Option<(f32, bool)> {
        Some(if at.x < 48.0 {
            (0.0, true)
        } else {
            (0.12, false)
        })
    }

    #[test]
    fn leaves_on_the_road_gather_at_its_kerb() {
        let patches = strew(
            &[TREE; 8].map(|t| Tree { foot: t.foot, ..t }),
            300.0,
            street,
        );
        assert!(patches.len() > 20);
        let on_road: Vec<f32> = (patches.iter().map(|p| p.at.x))
            .filter(|x| *x < 48.0)
            .collect();
        assert!(!on_road.is_empty());
        assert!(on_road.iter().all(|x| *x > 47.0), "{on_road:?}");
        assert!(patches.iter().any(|p| p.at.x > 48.5));
    }

    #[test]
    fn the_patches_lie_on_the_ground_and_stay_on_their_tile() {
        let slope = |at: Vec2| Some((0.1 * at.x, false));
        let edge = Tree {
            foot: Vec3::new(1.0, 20.0, 0.1),
            ..TREE
        };
        let patches = strew(&[edge, TREE], 300.0, slope);
        assert!(patches.iter().all(|p| p.at.min_element() >= p.half));
        let meshes = patch_meshes(&patches, slope);
        let corners: usize = meshes.iter().map(|m| m.1.positions.len()).sum();
        assert_eq!(corners, patches.len() * OCTAGON.len());
        for (origin, m) in &meshes {
            let [x0, y0, x1, y1] = seen_from(origin.as_dvec3());
            for t in m.indices.chunks_exact(3) {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| m.positions[i as usize]);
                assert!((b - a).cross(c - a).z > 0.0, "seen from above");
            }
            for v in &m.positions {
                let at = *origin + *v;
                let far = (REACH - 2.0) as f64;
                assert!(at.x as f64 - x0 > far && x1 - at.x as f64 > far);
                assert!(at.y as f64 - y0 > far && y1 - at.y as f64 > far);
                assert!((at.z - LIFT - 0.1 * at.x).abs() < 1e-3);
            }
        }
    }

    #[test]
    fn in_a_wood_every_tree_has_its_leaves() {
        let wood: Vec<Tree> = (0..900)
            .map(|i| Tree {
                foot: Vec3::new(
                    5.0 + (i % 30) as f32 * 9.9,
                    5.0 + (i / 30) as f32 * 9.9,
                    0.0,
                ),
                width: 5.0,
                ..TREE
            })
            .collect();
        let patches = strew(&wood, 300.0, |_| Some((0.0, false)));
        assert!(patches.len() <= PATCHES_PER_TILE);
        for t in &wood {
            let near = |p: &&Patch| p.at.distance(t.foot.truncate()) < 4.5;
            assert!(patches.iter().any(|p| near(&p)), "{}", t.foot);
        }
    }

    #[test]
    fn nothing_lies_where_there_is_no_ground() {
        assert!(strew(&[TREE], 300.0, |_| None).is_empty());
    }

    #[test]
    fn the_picture_is_leaves_with_gaps_and_an_empty_rim() {
        let p = leaves_picture();
        let solid = p.rgba.chunks_exact(4).filter(|t| t[3] > 0).count();
        let share = solid as f32 / (2 * TEXELS * TEXELS) as f32;
        assert!((0.1..0.5).contains(&share), "{share}");
        assert!(p.rgba[..2 * TEXELS * 4].chunks_exact(4).all(|t| t[3] == 0));
    }
}
