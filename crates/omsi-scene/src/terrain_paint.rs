//! Terrain paint masks, vegetation sway, seasonal textures and surface maps.
use super::*;

/// A texture of a tile's own (its night light map, the roads' cut, a ground paint mask) for
/// the GPU: one level as always, compressed where the device takes blocks and the picture
/// stays close (`mask`: only the alpha channel is read).
pub(super) fn tile_texture(img: Image, mask: bool) -> TextureData {
    omsi_texture::gpu::prepare_single_level(img, mask).0
}

/// Edge (texels) a ground paint mask is brought up to before it is smoothed.
pub(super) const PAINT_MASK_MIN: usize = 512;

/// A ground paint mask made ready to be drawn: the editor's brush writes nothing but 0 and
/// 255, one texel every 0.6-3 m (2^params[0] texels a tile). Sampled as it is, the edge of
/// a car park or a field follows the texel grid, and the shader's sharpening (see
/// `fs_main`) turned that into hard steps - a staircase along every painted edge, metres
/// long where the edge runs nearly along the grid. Brought to at least
/// `PAINT_MASK_MIN` texels (bilinearly) and blurred by a little under one of its own
/// texels, the mask becomes a soft ramp whose half-way line is a smooth curve through the
/// steps' middles; the shader's sharpening then gives a crisp edge along that curve.
/// Returns the alpha as RGBA (white) and the new edge lengths.
pub(super) fn smooth_paint_mask(rgba: &[u8], w: usize, h: usize) -> (Vec<u8>, usize, usize) {
    let s = (PAINT_MASK_MIN / w.max(1))
        .max(1)
        .min(PAINT_MASK_MIN / h.max(1))
        .max(1);
    let (dw, dh) = (w * s, h * s);
    let src = |i: isize, j: isize| -> f32 {
        let i = i.clamp(0, w as isize - 1) as usize;
        let j = j.clamp(0, h as isize - 1) as usize;
        rgba[(j * w + i) * 4 + 3] as f32
    };
    // bilinear magnification, texel centres aligned as the GPU samples them
    let mut a = vec![0f32; dw * dh];
    for y in 0..dh {
        let fy = (y as f32 + 0.5) / s as f32 - 0.5;
        let (j0, ty) = (fy.floor() as isize, fy - fy.floor());
        for x in 0..dw {
            let fx = (x as f32 + 0.5) / s as f32 - 0.5;
            let (i0, tx) = (fx.floor() as isize, fx - fx.floor());
            let top = src(i0, j0) * (1.0 - tx) + src(i0 + 1, j0) * tx;
            let bottom = src(i0, j0 + 1) * (1.0 - tx) + src(i0 + 1, j0 + 1) * tx;
            a[y * dw + x] = top * (1.0 - ty) + bottom * ty;
        }
    }
    // separable Gaussian, sigma 0.85 of a source texel (edges clamped)
    let sigma = 0.85 * s as f32;
    let r = (sigma * 3.0).ceil() as isize;
    let kernel: Vec<f32> = (-r..=r)
        .map(|k| (-(k * k) as f32 / (2.0 * sigma * sigma)).exp())
        .collect();
    let norm: f32 = kernel.iter().sum();
    let mut tmp = vec![0f32; dw * dh];
    for y in 0..dh {
        let row = &a[y * dw..][..dw];
        for x in 0..dw {
            let mut acc = 0.0;
            for (k, wk) in kernel.iter().enumerate() {
                let xi = (x as isize + k as isize - r).clamp(0, dw as isize - 1) as usize;
                acc += row[xi] * wk;
            }
            tmp[y * dw + x] = acc / norm;
        }
    }
    let mut out = vec![255u8; dw * dh * 4];
    for y in 0..dh {
        for x in 0..dw {
            let mut acc = 0.0;
            for (k, wk) in kernel.iter().enumerate() {
                let yi = (y as isize + k as isize - r).clamp(0, dh as isize - 1) as usize;
                acc += tmp[yi * dw + x] * wk;
            }
            out[(y * dw + x) * 4 + 3] = (acc / norm).round().clamp(0.0, 255.0) as u8;
        }
    }
    (out, dw, dh)
}

/// The alpha (0..1) of an image at (u, v) in 0..1, sampled bilinearly with the texel
/// centres where the GPU has them (edges clamped).
pub(super) fn bilinear_alpha(img: &Image, u: f32, v: f32) -> f32 {
    let (w, h) = (img.width as isize, img.height as isize);
    let fx = u * w as f32 - 0.5;
    let fy = v * h as f32 - 0.5;
    let (x0, y0) = (fx.floor(), fy.floor());
    let (tx, ty) = (fx - x0, fy - y0);
    let a = |x: isize, y: isize| -> f32 {
        let x = x.clamp(0, w - 1) as usize;
        let y = y.clamp(0, h - 1) as usize;
        img.rgba[(y * w as usize + x) * 4 + 3] as f32 / 255.0
    };
    let (x0, y0) = (x0 as isize, y0 as isize);
    let top = a(x0, y0) * (1.0 - tx) + a(x0 + 1, y0) * tx;
    let bottom = a(x0, y0 + 1) * (1.0 - tx) + a(x0 + 1, y0 + 1) * tx;
    top * (1.0 - ty) + bottom * ty
}

/// Split the material slots of an object mesh whose texture carries `[terrainmapping]`
/// off into a mesh of their own. OMSI does not draw such a slot with its texture (the
/// stock ones are a 1x1 placeholder, TH_Wald's Gras01.dds a single green pixel): the slot
/// takes on the map's first ground texture, so that the grass on top of a rock, a
/// traffic island or a roundabout runs on seamlessly from the meadow around it. The split
/// mesh therefore gets the terrain's own uv (tile space, see `build_terrain_mesh`) for
/// the object placed at `pos`/`xf` on the tile at `origin`, and is drawn with the tile's
/// uncut base material. Returns the mesh without those slots and the split-off one.
#[cfg(test)]
pub(super) fn split_terrain_mapped(
    src: &MeshData,
    slots: &[usize],
    pos: DVec3,
    xf: Mat4,
    origin: DVec3,
) -> (MeshData, MeshData) {
    (
        terrain_rest(src, slots),
        terrain_ground(src, slots, pos, xf, origin),
    )
}

/// The mesh without its `[terrainmapping]` slots (see `split_terrain_mapped`): the same for
/// every placement of a type, so it is made once per type.
pub(super) fn terrain_rest(src: &MeshData, slots: &[usize]) -> MeshData {
    let mut rest = src.clone();
    rest.ranges.retain(|r| !slots.contains(&(r.2 as usize)));
    rest
}

/// The `[terrainmapping]` slots of a mesh in tile space (see `split_terrain_mapped`).
pub(super) fn terrain_ground(
    src: &MeshData,
    slots: &[usize],
    pos: DVec3,
    xf: Mat4,
    origin: DVec3,
) -> MeshData {
    let mut ground = MeshData {
        one_sided: src.one_sided,
        ..MeshData::default()
    };
    let mut map: HashMap<u32, u32> = HashMap::new();
    let to_tile = (pos - origin) / tile_size();
    for &(start, count, slot) in &src.ranges {
        if !slots.contains(&(slot as usize)) {
            continue;
        }
        for &k in &src.indices[start as usize..(start + count) as usize] {
            let v = *map.entry(k).or_insert_with(|| {
                let p = src.positions[k as usize];
                let local = xf.transform_point3(p).as_dvec3() / tile_size() + to_tile;
                ground.positions.push(p);
                ground.normals.push(
                    src.normals
                        .get(k as usize)
                        .copied()
                        .unwrap_or(glam::Vec3::Z),
                );
                ground
                    .uvs
                    .push(glam::Vec2::new(local.x as f32, local.y as f32));
                ground.positions.len() as u32 - 1
            });
            ground.indices.push(v);
        }
    }
    let n = ground.indices.len() as u32;
    if n > 0 {
        ground.ranges.push((0, n, 0));
    }
    ground
}

/// Two crossed unit quads (1 m wide, 1 m tall, centred at x=0, standing on z=0).
/// Windy trees: whether a scenery object is a plant whose leaves the wind moves - by its
/// `[groups]` (the stock "Trees LQ", "Deciduous", "Shrubbery", "Arbors", "Plants" and their
/// kin in other content), or, for an object filed in no group, by the words of its file's
/// name - and if so how much it gives to the wind. Not a `[tree]` (its cards have their
/// own) and not a backdrop (a forest painted on one wide card).
pub(super) fn vegetation_give_of(sco: &omsi_scenery::sco::SceneryObject) -> Option<f32> {
    // (not "wald": a whole DLC's objects are grouped as "Thüringer Wald", and its houses'
    // cut-out windows and railings swayed in the wind, #1775)
    const GROUP_WORDS: [&str; 17] = [
        "tree",
        "baum",
        "bäume",
        "baeume",
        "deciduous",
        "conifer",
        "shrub",
        "bush",
        "busch",
        "strauch",
        "hecke",
        "hedge",
        "plant",
        "pflanz",
        "arbor",
        "vegetation",
        "forest",
    ];
    const NAME_WORDS: [&str; 15] = [
        "tree",
        "trees",
        "baum",
        "shrub",
        "shrubbery",
        "bush",
        "busch",
        "strauch",
        "hecke",
        "hedge",
        "arbor",
        "chestnut",
        "kastanie",
        "palm",
        "plant",
    ];
    if sco.tree.is_some() {
        return None;
    }
    let groups: Vec<String> = sco
        .groups
        .iter()
        .map(|g| g.trim().to_lowercase())
        .filter(|g| !g.is_empty())
        .collect();
    if groups.iter().any(|g| g.contains("backdrop")) {
        return None;
    }
    let stem = sco
        .path
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    // (a group's words, each from its start: "German Street Side" holds "tree" within
    // "street", and every pole, sign, lamp, traffic light and fence of OMSI's own street
    // objects swayed in the wind with the trees)
    let plant = if groups.is_empty() {
        stem.split(|c: char| !c.is_alphabetic())
            .any(|w| NAME_WORDS.contains(&w))
    } else {
        groups.iter().any(|g| {
            g.split(|c: char| !c.is_alphabetic())
                .any(|word| GROUP_WORDS.iter().any(|w| word.starts_with(w)))
        })
    };
    plant.then(|| vegetation_give(&[&stem, &groups.join(" ")]))
}

/// The windy trees' pivot of a plant model's leaf slot (`MaterialExtra::sway`, mesh units):
/// the crown leaves the trunk where the slot's lowest leaves hang, and at a quarter of the
/// plant's height at least (a picture of the whole tree on crossed cards, trunk and all,
/// is one slot); a plant up to 3 m tall - a shrub, a hedge - bends from the ground.
pub(super) fn foliage_sway(
    meshes: &[(MeshData, Vec<omsi_o3d::Material>, Vec<MaterialDef>)],
    mesh: &MeshData,
    slot: u32,
    give: f32,
) -> Option<[f32; 3]> {
    let (lo, hi) = meshes
        .iter()
        .flat_map(|(m, _, _)| m.positions.iter())
        .fold((f32::MAX, f32::MIN), |(lo, hi), p| {
            (lo.min(p.z), hi.max(p.z))
        });
    let leaf_lo = mesh
        .ranges
        .iter()
        .filter(|r| r.2 == slot)
        .flat_map(|r| {
            mesh.indices
                .get(r.0 as usize..(r.0 + r.1) as usize)
                .unwrap_or(&[])
        })
        .filter_map(|&i| mesh.positions.get(i as usize))
        .fold(f32::MAX, |lo, p| lo.min(p.z));
    let height = hi - lo;
    if !(height > 0.2) || leaf_lo == f32::MAX {
        return None;
    }
    let pivot = if height <= 3.0 {
        lo
    } else {
        leaf_lo.max(lo + 0.25 * height)
    };
    (hi - pivot > 0.1).then_some([pivot, hi, if height <= 3.0 { 0.5 * give } else { give }])
}

/// Whether the leaf pictures of a plant's slot mostly stand one way, by the area facing each
/// way: a hedge, a row of bushes along a road. Crossed cards share it evenly.
pub(super) fn leaves_stand_one_way(mesh: &MeshData, slot: u32) -> bool {
    let (mut xx, mut xy, mut yy) = (0.0f32, 0.0f32, 0.0f32);
    for r in mesh.ranges.iter().filter(|r| r.2 == slot) {
        let range = r.0 as usize..(r.0 + r.1) as usize;
        for t in mesh.indices.get(range).unwrap_or(&[]).chunks_exact(3) {
            let at = |k: usize| mesh.positions.get(t[k] as usize);
            let (Some(a), Some(b), Some(c)) = (at(0), at(1), at(2)) else {
                continue;
            };
            // (twice the triangle's area long; what lies flat faces no way)
            let n = (*b - *a).cross(*c - *a);
            let len = n.length();
            if len > 1e-9 {
                xx += n.x * n.x / len;
                xy += n.x * n.y / len;
                yy += n.y * n.y / len;
            }
        }
    }
    let sum = xx + yy;
    let across = 0.5 * (sum - ((xx - yy).powi(2) + 4.0 * xy * xy).sqrt());
    sum > 1e-6 && across < 0.25 * sum
}

/// How much a tree gives to the wind by its kind (windy trees): a conifer's needles and
/// stiff whorls of branches move less than a broadleaf's crown.
pub(super) fn vegetation_give(names: &[&str]) -> f32 {
    const CONIFER: [&str; 12] = [
        "fir", "tanne", "fichte", "kiefer", "pine", "spruce", "conifer", "nadel", "cypress",
        "zypresse", "thuja", "larch",
    ];
    let conifer = names.iter().any(|n| {
        let n = n.to_ascii_lowercase();
        CONIFER.iter().any(|c| n.contains(c))
    });
    if conifer { 0.6 } else { 1.0 }
}

/// The windy trees' pivot of a `[tree]`'s cards (`MaterialExtra::sway`, in the card's units
/// of its height): the crown leaves the trunk at about a quarter of the picture's height; a
/// shrub (a type no taller than 3 m) bends from the ground.
pub(super) fn tree_card_sway(ot: &ObjectType, texture: &str) -> [f32; 3] {
    let shrub = ot
        .sco
        .tree
        .as_ref()
        .is_some_and(|t| t.2 > 0.0 && t.2 <= 3.0);
    let path = ot.sco.path.to_string_lossy();
    [
        if shrub {
            SHRUB_CARD_PIVOT
        } else {
            TREE_CARD_PIVOT
        },
        1.0,
        vegetation_give(&[texture, &path]),
    ]
}

/// How a `[tree]`'s crossed cards stand for an object turned by `heading` (degrees,
/// clockwise from above). Omsi.exe does not turn the cards with the object: it reads the
/// angle of the object's x axis back from its quaternion (0x7efda8 - counter-clockwise from
/// east, 0x7efb8c) and hands that angle to D3DXMatrixRotationY (0x774444), which turns the
/// other way round in its left-handed frame - the cards stand mirrored about north against
/// the object, counter-clockwise by the heading. Turned with the object as here before, a
/// map's tree showed its picture's planes at other angles than in OMSI (alike only at
/// multiples of 45 degrees).
pub(super) fn tree_card_turn(heading: f64) -> Mat4 {
    Mat4::from_rotation_z(heading.to_radians() as f32)
}

/// Where a `[tree]` card's crown leaves its trunk, and a shrub's (of the card's height).
pub(super) const TREE_CARD_PIVOT: f32 = 0.28;
pub(super) const SHRUB_CARD_PIVOT: f32 = 0.03;

pub(super) fn tree_quad_mesh() -> MeshData {
    // Each card is a small grid of quads rather than one: a flat grid is the same picture,
    // and it gives the windy trees (shader.wgsl `tree_sway`) vertices to bend the crown by
    // while the trunk below the pivot stays where it stands. The rows lie on the pivots
    // (the bend starts exactly there) and evenly over the crown, enough for its curve; the
    // bend is the same across the card, so two columns do (the boughs' lobes are a crown
    // wide). 12 quads a side: every tree of a forest pays for it.
    const TREE_COLS: u32 = 2;
    const ROWS: [f32; 7] = [
        0.0,
        SHRUB_CARD_PIVOT,
        TREE_CARD_PIVOT,
        0.46,
        0.64,
        0.82,
        1.0,
    ];
    const TREE_ROWS: u32 = ROWS.len() as u32 - 1;
    let mut m = MeshData::default();
    for (dx, dy) in [(0.5f32, 0.0f32), (0.0, 0.5)] {
        let base = m.positions.len() as u32;
        for r in 0..=TREE_ROWS {
            for c in 0..=TREE_COLS {
                let u = c as f32 / TREE_COLS as f32;
                let z = ROWS[r as usize];
                let sx = u * 2.0 - 1.0;
                m.positions.push(glam::Vec3::new(dx * sx, dy * sx, z));
                m.normals.push(glam::Vec3::Z);
                m.uvs.push(glam::Vec2::new(u, 1.0 - z));
            }
        }
        let at = |c: u32, r: u32| base + r * (TREE_COLS + 1) + c;
        for r in 0..TREE_ROWS {
            for c in 0..TREE_COLS {
                let (a, b, cc, d) = (at(c, r), at(c + 1, r), at(c + 1, r + 1), at(c, r + 1));
                // both sides
                m.indices
                    .extend_from_slice(&[a, b, cc, a, cc, d, a, cc, b, a, d, cc]);
            }
        }
    }
    m.ranges.push((0, m.indices.len() as u32, 0));
    m
}

/// Where textures are looked up for a given content directory.
/// How far a road surface may ride above the ground and still have the ground cut away
/// under it. Anything higher is a bridge or an embankment, where cutting would open a hole.
/// `OMSI_HEIGHTPROFILE_GROUND=1`: the wheels stand on the splines' `[heightprofile]`s as
/// they did before, instead of on the drawn splines as Omsi.exe stands them (A/B runs).
pub(super) fn heightprofile_ground() -> bool {
    // (global: an environment switch read once per process, asked by the staging threads)
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| omsi_cfg::flags::OMSI_HEIGHTPROFILE_GROUND.is_set())
}

pub(super) use omsi_sim::world_data::surface_flush;

/// Whether a texture name resolves to the season's own copy of it (`texture\WinterSnow\…`,
/// or a folder the season falls back to):
/// a vehicle that brings its own winter picture keeps it.
pub(super) fn seasonal_texture(name: &str, dirs: &[&Path]) -> bool {
    let seasons = omsi_texture::season_folders();
    match omsi_texture::find_texture(name, dirs) {
        Some(p) if !seasons.is_empty() => p.components().any(|c| {
            let c = c.as_os_str().to_string_lossy();
            seasons.iter().any(|s| c.eq_ignore_ascii_case(s))
        }),
        _ => false,
    }
}

pub fn texture_dirs(root: &Path, content_dir: &Path) -> Vec<PathBuf> {
    // (found whatever its case: `Texture` of a parked car's folder on Linux, whose file
    // system tells `texture` from `Texture`, left the car white)
    let mut dirs = vec![
        omsi_cfg::resolve_path(content_dir, "texture"),
        content_dir.to_path_buf(),
    ];
    // vehicle folders keep the model in `model\` and the textures in `texture\` next to it
    if let Some(parent) = content_dir.parent() {
        dirs.push(omsi_cfg::resolve_path(parent, "texture"));
    }
    dirs.push(omsi_cfg::resolve_path(root, "Texture"));
    dirs
}

/// The `.surf` map of a texture: a picture named after the texture as the content asks for
/// it, plus `.surf` (`str_kopfgr01.bmp.surf`, also beside a `.dds`). Its red channel is the
/// bumpiness of a road drawn with the texture ([`HeightMap`]), which OMSI 2 lays under the
/// wheels (#886). Loaded once per file.
///
/// The map need not lie beside the picture: OMSI keeps `str_asphdrk_bad.bmp` in one add-on's
/// texture folder and its `.surf` in another road pack's. Look beside the picture first, then
/// in every folder the content asks textures from, or a plain road whose map sits in the
/// spline's own folder stays smooth because a global copy of the `.bmp` won the lookup (#3502).
///
/// [`HeightMap`]: omsi_geometry::HeightMap
pub fn surf_map(texture: &str, dirs: &[&Path]) -> Option<Arc<omsi_geometry::HeightMap>> {
    // (global, not a field of `World`: a memo of what the file holds, the same whatever map
    // is open, so a new `World` reads nothing twice; the tests ask without a `World`)
    static MEMO: std::sync::OnceLock<
        Mutex<HashMap<PathBuf, Option<Arc<omsi_geometry::HeightMap>>>>,
    > = std::sync::OnceLock::new();
    // OMSI_NO_SURF: every road as smooth as before (A/B)
    if omsi_cfg::flags::OMSI_NO_SURF.is_set() {
        return None;
    }
    let found = omsi_texture::find_texture(texture, dirs)?;
    let dir = found.parent()?;
    let req = texture.trim().replace('\\', "/");
    let base = req.rsplit('/').next().unwrap_or(&req).to_string();
    let found_name = found.file_name()?.to_string_lossy().into_owned();
    let names = [base, found_name];
    // (beside the picture first, then the content's own texture folders: a map in the
    // spline's folder is missed if the `.bmp` was found in a pack consulted later)
    let path = std::iter::once(dir)
        .chain(dirs.iter().copied())
        .flat_map(|d| {
            names.iter().map(move |n| {
                // through the VFS: a texture found in a mounted archive has its map in there too
                omsi_cfg::resolve_path(d, &format!("{n}.surf"))
            })
        })
        .find(|p| omsi_cfg::vfs::is_file(p))?;
    let memo = MEMO.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(m) = memo.lock().get(&path) {
        return m.clone();
    }
    let map = match omsi_texture::decode_file(&path) {
        Ok(img) => {
            omsi_geometry::HeightMap::from_rgba(img.width as usize, img.height as usize, &img.rgba)
                .map(Arc::new)
        }
        Err(e) => {
            log::warn!("{e}");
            None
        }
    };
    memo.lock().insert(path, map.clone());
    map
}

/// OMSI's `[surface]` id of a texture (0 asphalt, 1 concrete, 2 cobblestone, 3 dirt,
/// 4 grass, 5 gravel, 6 snow, 7 deep snow): what its `.cfg` says, as Omsi.exe hands it to
/// the scripts (`Axle_SurfaceID_`), and the ambience's tyres roll on. Few textures have
/// one - the stock ones of the roads and crossings mostly do, a map's ground textures and
/// most add-ons' not - so a texture without is told by its name (`gras`, `schotter`,
/// `kopfstein` …); a name that says nothing is asphalt, OMSI's own default. Memoised.
pub fn surface_id(texture: &str, dirs: &[&Path]) -> u8 {
    surface_of(texture, dirs).0
}

/// The surface byte OMSI's tyres read of a texture, as OMSI composes it from the texture's
/// `.cfg`: the `[surface]` id ([`surface_id`]), plus 0x20 for a texture that gets
/// wet (`[moisture]` or `[puddles]`) and 0x40 for one water stands on (`[puddles]`). The
/// scripts get the id alone (`Axle_SurfaceID_`, its low five bits).
pub fn surface_byte(texture: &str, dirs: &[&Path]) -> u8 {
    let (id, moisture, puddles) = surface_of(texture, dirs);
    id.wrapping_add(if moisture || puddles { 0x20 } else { 0 })
        .wrapping_add(if puddles { 0x40 } else { 0 })
}

/// A texture's `[surface]` id and its `[moisture]` and `[puddles]`. Memoised.
fn surface_of(texture: &str, dirs: &[&Path]) -> (u8, bool, bool) {
    static MEMO: std::sync::OnceLock<Mutex<HashMap<PathBuf, (u8, bool, bool)>>> =
        std::sync::OnceLock::new();
    let Some(found) = omsi_texture::find_texture(texture, dirs) else {
        return (surface_by_name(texture), false, false);
    };
    let memo = MEMO.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(known) = memo.lock().get(&found) {
        return *known;
    }
    let cfg = omsi_texture::cfg_path(texture, &found).map(|c| omsi_texture::TextureCfg::load(&c));
    let known = match cfg {
        Some(c) if c.surface_given => (c.surface.clamp(0, 255) as u8, c.moisture, c.puddles),
        Some(c) => (surface_by_name(texture), c.moisture, c.puddles),
        None => (surface_by_name(texture), false, false),
    };
    memo.lock().insert(found, known);
    known
}

/// The `[surface]` a texture's file name suggests (German and English names of the stock
/// and the common add-on textures).
pub fn surface_by_name(texture: &str) -> u8 {
    let n = texture
        .replace('\\', "/")
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let has = |keys: &[&str]| keys.iter().any(|k| n.contains(k));
    if has(&["schnee", "snow"]) {
        6
    } else if has(&[
        "kopfstein",
        "kopfgr",
        "cobble",
        "pflaster",
        "sett",
        "waschpfl",
    ]) {
        2
    } else if has(&[
        "schotter",
        "kies",
        "gravel",
        "splitt",
        "ballast",
        "gleisbett",
    ]) {
        5
    } else if has(&["gras", "rasen", "wiese", "meadow", "lawn", "gruen"]) {
        4
    } else if has(&[
        "sand", "erde", "dirt", "mud", "matsch", "feld", "acker", "field", "soil", "lehm",
        "waldweg", "forest",
    ]) {
        3
    } else if has(&[
        "beton", "concrete", "platte", "gehweg", "verbund", "pavement", "sidewalk", "wabenst",
        "gw_",
    ]) {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod surface_byte_tests {
    /// The tyres' surface byte: the `[surface]` id with 0x20 for a texture that gets wet and
    /// 0x40 more for one that holds puddles; the id alone without a `.cfg`.
    #[test]
    fn a_texture_s_cfg_says_what_water_it_takes() {
        let dir =
            std::env::temp_dir().join(format!("openomsi-surface-byte-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tex = |name: &str, cfg: Option<&str>| {
            std::fs::write(dir.join(name), b"BM").unwrap();
            if let Some(c) = cfg {
                std::fs::write(dir.join(format!("{name}.cfg")), c).unwrap();
            }
        };
        tex("sb_asphalt.bmp", Some("[moisture]\r\n"));
        tex("sb_concrete.bmp", Some("[surface]\r\n1\r\n[puddles]\r\n"));
        tex(
            "sb_cobbles.bmp",
            Some("[surface]\r\n2\r\n[moisture]\r\n[puddles]\r\n"),
        );
        tex("sb_gras.bmp", None);
        let dirs = [dir.as_path()];
        let byte = |t: &str| super::surface_byte(t, &dirs);
        assert_eq!(byte("sb_asphalt.bmp"), 0x20);
        assert_eq!(byte("sb_concrete.bmp"), 0x61);
        assert_eq!(byte("sb_cobbles.bmp"), 0x62);
        assert_eq!(byte("sb_gras.bmp"), super::surface_by_name("sb_gras.bmp"));
        assert_eq!(
            super::surface_id("sb_cobbles.bmp", &dirs),
            2,
            "the scripts' id"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Upright cards, each from one ground point to another, 5 m tall.
    fn cards(ground: &[([f32; 2], [f32; 2])]) -> MeshData {
        let mut m = MeshData::default();
        for (a, b) in ground {
            let i = m.positions.len() as u32;
            for (p, z) in [(a, 0.0), (b, 0.0), (b, 5.0), (a, 5.0)] {
                m.positions.push(glam::Vec3::new(p[0], p[1], z));
            }
            m.indices.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
        }
        m.ranges = vec![(0, m.indices.len() as u32, 0)];
        m
    }

    /// A row of bushes stands one way, with short cards across it too; a tree's crossed
    /// cards, wherever they point, do not (#4940).
    #[test]
    fn a_row_of_bushes_stands_one_way_and_crossed_cards_do_not() {
        let one_way = |g: &[([f32; 2], [f32; 2])]| leaves_stand_one_way(&cards(g), 0);
        let row = ([0.0, 0.0], [20.0, 0.0]);
        let across = |x: f32| ([x, -1.0], [x, 1.0]);
        assert!(one_way(&[row]));
        assert!(one_way(&[row, across(4.0), across(10.0), across(16.0)]));
        assert!(one_way(&[([0.0, 0.0], [14.0, 14.0])]));
        assert!(!one_way(&[
            ([-2.0, 0.0], [2.0, 0.0]),
            across(0.0),
            across(0.5)
        ]));
        assert!(!one_way(&[
            ([-2.0, -2.0], [2.0, 2.0]),
            ([-2.0, 2.0], [2.0, -2.0])
        ]));
        assert!(!leaves_stand_one_way(&cards(&[row]), 1), "another slot");
    }
}
