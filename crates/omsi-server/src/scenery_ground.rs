//! CPU mesh placement for static scenery ground surfaces.
//!
//! The first mesh of a [surface] object is part of OMSI's wheel ground.
//! Render-only ground layers do not become wheel collision. Static crossings
//! use their authored deformation field and explicit terrain-hole cutter mesh;
//! first meshes use their authored rest pose and attachments use their actual parent pose.

use crate::surfaces::{SurfaceCounts, raster_overlaps_tile};
use crate::world::HostWorld;
use glam::{DVec2, DVec3, Mat4};
use omsi_geometry::{MeshData, TileSurface};
use omsi_map::{MapObject, Terrain, tile::Tile, tile_size};
use omsi_model::Model;
use omsi_scenery::SceneryObject;
use omsi_world::map_index::{Pose, attachment_matrix, tile_row_objects};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const MAX_SURFACE_TRIANGLES: usize = 80_000;
const MAX_OBJECT_MESH_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone)]
enum SurfaceDef {
    None,
    Unsupported,
    Geometry {
        mesh: Option<Arc<MeshData>>,
        drivable: bool,
        holes: Vec<Arc<MeshData>>,
    },
}

pub(crate) struct ScenerySurfaces {
    definitions: HashMap<PathBuf, SurfaceDef>,
}

impl ScenerySurfaces {
    pub(crate) fn new() -> Self {
        Self {
            definitions: HashMap::new(),
        }
    }

    fn load(&mut self, def: &SceneryObject) -> SurfaceDef {
        let key = def.path.clone();
        if let Some(previous) = self.definitions.get(&key) {
            return previous.clone();
        }
        if self.definitions.len() >= 256 {
            self.definitions.clear();
        }
        let result = Self::parse(def);
        self.definitions.insert(key, result.clone());
        result
    }

    fn parse(def: &SceneryObject) -> SurfaceDef {
        if def.tree.is_some() || def.is_help_arrow {
            return SurfaceDef::None;
        }
        let Some((sco, model, directory)) = resolved_model(def) else {
            return SurfaceDef::Unsupported;
        };
        let first = if model.lods.is_empty() {
            model.meshes.first()
        } else {
            model.lod_meshes(0).first()
        };
        let invisible_drive = sco.surface && first.is_none() && sco.collision_mesh.is_some();
        if sco.only_editor && !invisible_drive {
            return SurfaceDef::None;
        }
        // The visual host honors terrainhole cutters even on objects that
        // have no renderable ground surface (tunnel mouths, crossing helpers).
        let mut holes = Vec::new();
        for (hole_dir, name) in sco.terrain_hole_sources(&model) {
            let Some(hole) = load_checked_mesh(hole_dir, name, false) else {
                return SurfaceDef::Unsupported;
            };
            holes.push(hole);
        }
        let surface = sco.surface || sco.render_type.is_ground_layer();
        if !surface && holes.is_empty() {
            return SurfaceDef::None;
        }
        let mesh = if surface {
            // Rendered surface objects use their authored first mesh, as in the
            // graphical ground raster. An invisible surface uses its collision mesh.
            let original = if let Some(first) = first {
                load_checked_mesh(&directory, &first.file, true)
            } else if invisible_drive {
                let name = sco.collision_mesh.as_deref().unwrap_or_default();
                load_checked_mesh(&directory, name, true).or_else(|| {
                    load_checked_mesh(sco.path.parent().unwrap_or(Path::new("")), name, true)
                })
            } else {
                None
            };
            let Some(original) = original else {
                return SurfaceDef::Unsupported;
            };
            let mut mesh = (*original).clone();
            if let Some(name) = &sco.crossing_height_deformation {
                let Some(field) = load_deformation(&directory, name) else {
                    return SurfaceDef::Unsupported;
                };
                warp_surface_mesh(&mut mesh, &field);
            }
            Some(Arc::new(mesh))
        } else {
            None
        };
        SurfaceDef::Geometry {
            mesh,
            drivable: sco.surface,
            holes,
        }
    }
}

/// Read model tags from the same file and directory as the visual host.
fn resolved_model(def: &SceneryObject) -> Option<(SceneryObject, Model, PathBuf)> {
    let parent = def.path.parent().unwrap_or(Path::new(""));
    let (model, directory) = match def.model_file.as_deref() {
        Some(file) => {
            let path = omsi_cfg::resolve_path(parent, file);
            let model = Model::load(&path).ok()?;
            (model, path.parent()?.to_path_buf())
        }
        None => (def.model.clone(), parent.to_path_buf()),
    };
    let mut sco = def.clone();
    sco.inherit_model_tags(&model);
    Some((sco, model, directory))
}

/// Reject oversized, missing or malformed map meshes before triangle indexing.
fn load_checked_mesh(directory: &Path, name: &str, model_first: bool) -> Option<Arc<MeshData>> {
    let model = omsi_cfg::resolve_path(&omsi_cfg::resolve_path(directory, "model"), name);
    let direct = omsi_cfg::resolve_path(directory, name);
    let paths = if model_first {
        [model, direct]
    } else {
        [direct, model]
    };
    let path = paths.into_iter().find(|p| omsi_cfg::vfs::is_file(p))?;
    if std::fs::metadata(&path).is_ok_and(|metadata| metadata.len() > MAX_OBJECT_MESH_BYTES) {
        return None;
    }
    let loaded = omsi_o3d::load_mesh(&path).ok()?;
    if loaded.triangles.len() > MAX_SURFACE_TRIANGLES
        || loaded.triangles.iter().any(|triangle| {
            triangle
                .indices
                .iter()
                .any(|&i| i as usize >= loaded.vertices.len())
        })
    {
        return None;
    }
    let mesh = omsi_geometry::mesh_from_o3d(&loaded);
    if mesh.indices.is_empty() || mesh.positions.iter().any(|point| !point.is_finite()) {
        return None;
    }
    Some(Arc::new(mesh))
}

/// Shared with the server's AI lane placement. The deformation field is in
/// the object's local XY; it is NOT sampled from the terrain under a bridge.
const MAX_DEFORMATION_FACES: usize = 4_096;

fn load_deformation(directory: &Path, name: &str) -> Option<Arc<MeshData>> {
    let field = load_checked_mesh(directory, name, true)?;
    (field.indices.len() / 3 <= MAX_DEFORMATION_FACES).then_some(field)
}

/// None means the object has no field, Err means an authored field is missing.
pub(crate) fn crossing_field(def: &SceneryObject) -> Result<Option<Arc<MeshData>>, ()> {
    let (sco, _, directory) = resolved_model(def).ok_or(())?;
    match sco.crossing_height_deformation {
        Some(name) => load_deformation(&directory, &name).map(Some).ok_or(()),
        None => Ok(None),
    }
}

/// Use the barycentric crossing-height lookup of the graphical host.
pub(crate) fn field_height(field: &MeshData, x: f32, y: f32) -> Option<f32> {
    let mut best: Option<f32> = None;
    for triangle in field.indices.chunks_exact(3) {
        let (Some(&a), Some(&b), Some(&c)) = (
            field.positions.get(triangle[0] as usize),
            field.positions.get(triangle[1] as usize),
            field.positions.get(triangle[2] as usize),
        ) else {
            continue;
        };
        let det = (b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y);
        if det.abs() < 1e-9 {
            continue;
        }
        let l1 = ((b.x - a.x) * (y - a.y) - (x - a.x) * (b.y - a.y)) / det;
        let l2 = ((x - a.x) * (c.y - a.y) - (c.x - a.x) * (y - a.y)) / det;
        let l0 = 1.0 - l1 - l2;
        if l0 >= -1e-4 && l1 >= -1e-4 && l2 >= -1e-4 {
            let height = l0 * a.z + l2 * b.z + l1 * c.z;
            best = Some(best.map_or(height, |old| old.max(height)));
        }
    }
    best
}

fn warp_surface_mesh(mesh: &mut MeshData, field: &MeshData) {
    for vertex in &mut mesh.positions {
        if let Some(height) = field_height(field, vertex.x, vertex.y) {
            vertex.z += height;
        }
    }
}

/// A stale crossing placed many metres under the terrain cannot punch a pit.
fn hole_is_buried(
    hole: &MeshData,
    rotation: &Mat4,
    pos: DVec3,
    ground_at: &dyn Fn(f64, f64) -> Option<f64>,
) -> bool {
    if hole.positions.is_empty() {
        return false;
    }
    let (mut top, mut ground) = (f64::NEG_INFINITY, f64::INFINITY);
    for vertex in &hole.positions {
        let world = rotation.transform_point3(*vertex).as_dvec3() + pos;
        let Some(height) = ground_at(world.x, world.y) else {
            return false;
        };
        top = top.max(world.z);
        ground = ground.min(height);
    }
    top + 10.0 < ground
}

/// Use the same attachment convention as the graphical host, including the
/// identity fallback for an authored attachment index beyond the parent list.
fn attached_pose(parent: Pose, def: &SceneryObject, obj: &MapObject) -> Pose {
    let attachment = def
        .attachments
        .get(obj.attach_index)
        .map(attachment_matrix)
        .unwrap_or(Mat4::IDENTITY);
    parent.attached(&attachment, obj.rot)
}

/// The rims of the holes that reach a tile, in tile space.
pub(crate) type HoleRims = HashMap<(i32, i32), Vec<Vec<DVec3>>>;

/// Cut an object's holes as the graphical host does (`World::tile_surface`).
fn cut_holes(
    holes: &[Arc<MeshData>],
    pose: Pose,
    rasters: &mut HashMap<(i32, i32), TileSurface>,
    hole_rims: &mut HoleRims,
    ground_at: &dyn Fn(f64, f64) -> Option<f64>,
) {
    for hole in holes {
        if hole_is_buried(hole, &pose.rot, pose.pos, ground_at) {
            continue;
        }
        let rims: Vec<_> = omsi_geometry::hole_mesh_rims(hole, &pose.rot, pose.pos)
            .iter()
            .map(|rim| omsi_geometry::inset_rim(rim))
            .collect();
        if !rims.is_empty() && omsi_geometry::rims_above_ground(&rims, ground_at) {
            continue;
        }
        let rims: Vec<_> = rims
            .into_iter()
            .map(|rim| {
                let ring: Vec<DVec2> = rim.iter().map(|p| p.truncate()).collect();
                (rim, ring)
            })
            .collect();
        let clean = !rims.is_empty()
            && (rims.iter()).all(|(_, ring)| !omsi_geometry::outline_crosses_itself(ring));
        for (&target, surface) in rasters.iter_mut() {
            if !raster_overlaps_tile(hole, &pose.rot, pose.pos, target) {
                continue;
            }
            if !clean {
                surface.rasterize_hole(hole, &pose.rot, pose.pos, target.0, target.1);
                continue;
            }
            let origin = DVec2::new(target.0 as f64, target.1 as f64) * tile_size();
            for (rim, ring) in &rims {
                surface.add_outline(ring, target.0, target.1);
                let local = rim.iter().map(|p| *p - origin.extend(0.0)).collect();
                hole_rims.entry(target).or_default().push(local);
            }
        }
    }
}

/// Bring the ground down to the rims of a tile's holes, as the graphical host draws it.
pub(crate) fn lay_ground(surface: &mut TileSurface, terrain: &Terrain, rims: &[Vec<DVec3>]) {
    let mut ground = omsi_geometry::build_terrain_mesh(terrain);
    omsi_geometry::merge_flat_ground(&mut ground, rims);
    for face in omsi_geometry::lay_ground_on_rims(&mut ground, rims) {
        surface.rim_ground.push_ground(face);
    }
    surface.rim_ground.build(tile_size() as f32);
}

impl HostWorld {
    fn static_scenery_pose(
        &mut self,
        key: (i32, i32),
        obj: &MapObject,
        def: &SceneryObject,
    ) -> Pose {
        let indexed = self
            .index
            .duplicates
            .get(&(key, obj.id))
            .copied()
            .or_else(|| {
                self.index
                    .objects
                    .get(&obj.id)
                    .and_then(|(owner, pos, rot)| (*owner == key).then_some((*pos, *rot)))
            });
        let base = DVec2::new(
            key.0 as f64 * tile_size() + obj.pos[0],
            key.1 as f64 * tile_size() + obj.pos[1],
        );
        let (pos, raw_rot) = if def.absolute_height() {
            (DVec3::new(base.x, base.y, obj.pos[2]), obj.rot)
        } else {
            indexed.unwrap_or_else(|| {
                let height = self
                    .terrain_height(base.x, base.y)
                    .map(f64::from)
                    .unwrap_or(0.0);
                (DVec3::new(base.x, base.y, obj.pos[2] + height), obj.rot)
            })
        };
        Pose {
            pos,
            rot: omsi_geometry::object_rotation(omsi_geometry::map_rotation(raw_rot)),
        }
    }

    /// Resolve attachment parents once per source tile. The authored order can
    /// contain forward references; a depth limit also rejects cyclic maps.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn scenery_pose(
        &mut self,
        root: &Path,
        key: (i32, i32),
        tile: &Tile,
        objects: &HashMap<i64, &MapObject>,
        poses: &mut HashMap<i64, Option<Pose>>,
        obj: &MapObject,
        depth: usize,
    ) -> Option<Pose> {
        if let Some(pose) = poses.get(&obj.id) {
            return *pose;
        }
        if depth >= 32 || !obj.rot.iter().all(|v| v.is_finite()) {
            return None;
        }
        let pose = if let Some(parent) = obj.parent_id {
            if let Some(parent_obj) = objects.get(&parent) {
                let pose =
                    self.scenery_pose(root, key, tile, objects, poses, parent_obj, depth + 1)?;
                let def = self.scenery(root, &parent_obj.file)?;
                attached_pose(pose, &def, obj)
            } else {
                // The map parser only accepts attachments to the first instance
                // of a spline row. Bound the row work for malformed custom maps.
                let row = tile.spline_attachments.iter().find(|a| a.id == parent)?;
                if !row.interval.is_finite()
                    || !row.range.is_finite()
                    || (row.interval > 0.0 && row.range / row.interval > 4096.0)
                {
                    return None;
                }
                let origin = DVec2::new(key.0 as f64 * tile_size(), key.1 as f64 * tile_size());
                let (_, first) = tile_row_objects(row, &tile.splines, origin, Some(&self.index))
                    .into_iter()
                    .find(|(_, placed)| placed.index == 0)?;
                let def = self.scenery(root, &row.file)?;
                attached_pose(first.pose, &def, obj)
            }
        } else {
            let def = self.scenery(root, &obj.file)?;
            self.static_scenery_pose(key, obj, &def)
        };
        let pose = (pose.pos.is_finite() && pose.rot.is_finite()).then_some(pose);
        poses.insert(obj.id, pose);
        pose
    }

    /// Publish authored static and height-field-deformed surfaces into the
    /// active tile rasters. No renderer, GPU mesh or texture is required.
    pub(crate) fn install_scenery_ground(
        &mut self,
        key: (i32, i32),
        tile: &Tile,
        rasters: &mut HashMap<(i32, i32), TileSurface>,
        hole_rims: &mut HoleRims,
        cache: &mut ScenerySurfaces,
        counts: &mut SurfaceCounts,
    ) {
        let root = self.data.snapshot().map.root.clone();
        let objects: HashMap<_, _> = tile
            .objects
            .iter()
            .chain(&tile.attach_objects)
            .map(|obj| (obj.id, obj))
            .collect();
        let mut poses = HashMap::new();
        for obj in tile.objects.iter().chain(&tile.attach_objects) {
            if obj.file.trim().is_empty() {
                continue;
            }
            let Some(def) = self.scenery(&root, &obj.file) else {
                counts.missing_definitions += 1;
                continue;
            };
            let loaded = cache.load(&def);
            let SurfaceDef::Geometry {
                mesh,
                drivable,
                holes,
            } = loaded
            else {
                if matches!(loaded, SurfaceDef::Unsupported) {
                    counts.pending_scenery_surfaces += 1;
                }
                continue;
            };
            let Some(pose) = self.scenery_pose(&root, key, tile, &objects, &mut poses, obj, 0)
            else {
                counts.pending_scenery_surfaces += 1;
                continue;
            };
            let ground = self.data.peek();
            let ground_at = |x: f64, y: f64| {
                let (tile, (x, y)) = omsi_map::world_to_tile_local(x, y);
                ground
                    .ground
                    .terrains
                    .get(&tile)
                    .map(|terrain| f64::from(terrain.sample(x as f32, y as f32)))
            };
            if let Some(mesh) = &mesh {
                for (&target, surface) in rasters.iter_mut() {
                    if raster_overlaps_tile(mesh, &pose.rot, pose.pos, target) {
                        surface.rasterize_kind(mesh, &pose.rot, pose.pos, target.0, target.1, true);
                        if drivable {
                            surface.add_drive_mesh(mesh, &pose.rot, pose.pos, target.0, target.1);
                        }
                        counts.placed_scenery_surfaces += 1;
                    }
                }
            }
            cut_holes(&holes, pose, rasters, hole_rims, &ground_at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn surface_attachment_uses_the_parent_transform() {
        let parent = Pose {
            pos: DVec3::new(20.0, 30.0, 4.0),
            rot: Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2),
        };
        let mut def = SceneryObject::default();
        def.attachments.push(omsi_scenery::sco::Attachment {
            ops: vec![("attach_trans".into(), vec![2.0, 0.0, 3.0])],
        });
        let obj = MapObject::default();
        let pose = attached_pose(parent, &def, &obj);
        assert!((pose.pos - DVec3::new(20.0, 32.0, 7.0)).length() < 1e-5);
    }

    /// A road in a cutting, half of it in the next tile: the ground beside it comes down to its
    /// rim, as in the game.
    #[test]
    fn the_ground_comes_down_to_the_rim_of_a_hole_on_both_tiles() {
        let hole = Arc::new(MeshData {
            positions: vec![
                Vec3::new(-10.0, 0.0, 0.0),
                Vec3::new(10.0, 0.0, 0.0),
                Vec3::new(10.0, 10.0, 0.0),
                Vec3::new(-10.0, 10.0, 0.0),
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
            ..Default::default()
        });
        let edge = tile_size();
        let pose = Pose {
            pos: DVec3::new(edge, 102.0, 1.0),
            rot: Mat4::IDENTITY,
        };
        let mut hill = Terrain::flat();
        hill.heights.fill(5.0);
        let tiles = [(0, 0), (1, 0)];
        let mut rasters = HashMap::from(tiles.map(|key| (key, TileSurface::new(128))));
        let mut rims = HoleRims::new();
        cut_holes(&[hole], pose, &mut rasters, &mut rims, &|_, _| Some(5.0));
        for (key, x) in tiles.into_iter().zip([edge - 5.0, 5.0]) {
            let surface = rasters.get_mut(&key).unwrap();
            lay_ground(surface, &hill, &rims[&key]);
            surface.finish();
            assert!(surface.cut_at(x as f32, 107.0, 5.0, 0.12), "{key:?}");
            let beside = surface.ground_height(&hill, x as f32, 101.99);
            assert!((beside - 1.0).abs() < 0.2, "{key:?}: {beside}");
            assert_eq!(surface.ground_height(&hill, x as f32, 90.0), 5.0);
        }
    }

    #[test]
    fn crossing_field_deforms_only_covered_vertices() {
        let field = MeshData {
            positions: vec![
                Vec3::new(0.0, 0.0, 2.0),
                Vec3::new(10.0, 0.0, 2.0),
                Vec3::new(0.0, 10.0, 2.0),
            ],
            indices: vec![0, 1, 2],
            ..Default::default()
        };
        let mut crossing = MeshData {
            positions: vec![Vec3::new(2.0, 2.0, 1.0), Vec3::new(20.0, 20.0, 1.0)],
            indices: vec![0, 1, 1],
            ..Default::default()
        };
        warp_surface_mesh(&mut crossing, &field);
        assert!((crossing.positions[0].z - 3.0).abs() < 1e-5);
        assert!((crossing.positions[1].z - 1.0).abs() < 1e-5);
    }

    #[test]
    fn explicit_terrain_hole_cuts_even_without_a_surface_object() {
        let hole = MeshData {
            positions: vec![
                Vec3::new(4.0, 4.0, 0.0),
                Vec3::new(16.0, 4.0, 0.0),
                Vec3::new(16.0, 16.0, 0.0),
                Vec3::new(4.0, 16.0, 0.0),
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
            ..Default::default()
        };
        let mut surface = TileSurface::new(128);
        surface.rasterize_hole(&hole, &Mat4::IDENTITY, DVec3::ZERO, 0, 0);
        surface.finish();
        assert!(surface.cut_at(10.0, 10.0, 0.0, 0.12));
        assert!(!surface.cut_at(30.0, 30.0, 0.0, 0.12));
    }

    #[test]
    fn deeply_buried_hole_is_not_applied_to_road_terrain() {
        let hole = MeshData {
            positions: vec![
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(4.0, 0.0, 0.0),
                Vec3::new(0.0, 4.0, 0.0),
            ],
            indices: vec![0, 1, 2],
            ..Default::default()
        };
        assert!(hole_is_buried(
            &hole,
            &Mat4::IDENTITY,
            DVec3::ZERO,
            &|_, _| Some(30.0),
        ));
        assert!(!hole_is_buried(
            &hole,
            &Mat4::IDENTITY,
            DVec3::ZERO,
            &|_, _| Some(0.0),
        ));
    }

    #[test]
    fn rotated_surface_geometry_can_reach_a_neighbor() {
        let mesh = MeshData {
            positions: vec![
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(20.0, 0.0, 0.0),
                Vec3::new(0.0, 20.0, 0.0),
            ],
            indices: vec![0, 1, 2],
            ..Default::default()
        };
        let pos = DVec3::new(tile_size() - 5.0, 5.0, 0.0);
        assert!(raster_overlaps_tile(&mesh, &Mat4::IDENTITY, pos, (1, 0)));
        assert!(!raster_overlaps_tile(&mesh, &Mat4::IDENTITY, pos, (2, 0)));
    }
}
