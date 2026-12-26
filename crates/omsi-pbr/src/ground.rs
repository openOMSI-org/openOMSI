//! Which textures of a map lie on the ground: its splines' and ground layers', and those of
//! objects that are roads (a crossing, a bus station, a whole street of Hamburg's), told from
//! a building's by their meshes.

use glam::Vec3;
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

/// An object's folder and its texture's name without the extension, both lower case: one
/// texture in all its seasons (`texture/winter/`).
type Key = (String, String);

/// Higher over its object's origin than this (m), a flat face may be a roof (or a street on a
/// hill: Hamburg's are modelled at their height).
const ROOF: f32 = 3.0;
/// The least a road texture covers below that (m2): less is a roof's, a step's or a bench's.
const LEAST: f32 = 30.0;

pub(crate) struct Ground(HashSet<Key>);

fn key(rel: &str) -> Option<Key> {
    let l = rel.replace('\\', "/").to_ascii_lowercase();
    let at = l.find("/texture/").or_else(|| l.find("/model/"))?;
    let name = l.rsplit('/').next()?;
    Some((
        l[..at].to_string(),
        name.rsplit_once('.').map_or(name, |n| n.0).to_string(),
    ))
}

impl Ground {
    /// From the map's files: a texture most of whose faces in the objects' meshes face up,
    /// enough of them down at the ground. (A road's kerbs share it; a building's picture is
    /// on its walls as much as on its roof.)
    pub fn of(files: &[(String, PathBuf)]) -> Ground {
        let meshes = files.par_iter().filter(|(rel, _)| {
            let l = rel.to_ascii_lowercase();
            l.starts_with("sceneryobjects/") && (l.ends_with(".o3d") || l.ends_with(".x"))
        });
        let areas = meshes
            .filter_map(|(rel, src)| Some((key(rel)?.0, omsi_o3d::load_mesh(src).ok()?)))
            .map(|(folder, mesh)| areas(&folder, &mesh))
            .reduce(HashMap::new, |mut a, b| {
                for (k, v) in b {
                    let e = a.entry(k).or_insert(Vec3::ZERO);
                    *e += v;
                }
                a
            });
        let ground = |a: Vec3| a.x >= LEAST && a.y >= 0.6 * a.z;
        Ground(
            areas
                .into_iter()
                .filter(|a| ground(a.1))
                .map(|a| a.0)
                .collect(),
        )
    }

    /// Whether the texture `rel` (relative to its content root) lies on the ground.
    pub fn has(&self, rel: &str) -> bool {
        !rel.to_ascii_lowercase().starts_with("sceneryobjects/")
            || key(rel).is_some_and(|k| self.0.contains(&k))
    }
}

/// Each texture's area in a mesh (m2): facing up down at the ground, facing up, in all. (A mesh file has y up, as
/// Direct3D has it.)
fn areas(folder: &str, mesh: &omsi_o3d::Mesh) -> HashMap<Key, Vec3> {
    let mut out = HashMap::new();
    for t in &mesh.triangles {
        let Some(m) = mesh.materials.get(t.material as usize) else {
            continue;
        };
        let [Some(a), Some(b), Some(c)] = t.indices.map(|i| mesh.vertices.get(i as usize)) else {
            continue;
        };
        let across = (b.position - a.position).cross(c.position - a.position);
        let area = across.length() / 2.0;
        // (the way a face looks is its vertices' normal; the winding differs between files)
        let up = across.y.abs() > 0.9 * across.length() && a.normal.y > 0.5;
        let name = m.texture.replace('\\', "/").to_ascii_lowercase();
        let name = name.rsplit('/').next().unwrap_or_default();
        let stem = name.rsplit_once('.').map_or(name, |n| n.0);
        let e = out
            .entry((folder.to_string(), stem.to_string()))
            .or_insert(Vec3::ZERO);
        let low = up && a.position.y < ROOF;
        *e += area * Vec3::new(low.into(), up.into(), 1.0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec2;

    /// A square of its own material, textured `texture`.
    fn square(mesh: &mut omsi_o3d::Mesh, texture: &str, at: Vec3, u: Vec3, v: Vec3) {
        let first = mesh.vertices.len() as u32;
        let normal = u.cross(v).normalize();
        for p in [at, at + u, at + u + v, at + v] {
            mesh.vertices.push(omsi_o3d::Vertex {
                position: p,
                normal,
                uv: Vec2::ZERO,
            });
        }
        for i in [[0, 1, 2], [0, 2, 3]] {
            mesh.triangles.push(omsi_o3d::Triangle {
                indices: i.map(|i| first + i),
                material: mesh.materials.len() as u16,
            });
        }
        mesh.materials.push(omsi_o3d::Material {
            diffuse: [1.0; 4],
            specular: [0.0; 3],
            emissive: [0.0; 3],
            specular_power: 0.0,
            texture: texture.into(),
            metallic_roughness: None,
        });
    }

    #[test]
    fn a_road_is_ground_and_a_wall_a_roof_and_a_ceiling_are_not() {
        let (x, y, z) = (Vec3::X * 10.0, Vec3::Y * 10.0, Vec3::Z * 10.0);
        let mut m = omsi_o3d::Mesh::default();
        square(&mut m, "Road.bmp", Vec3::ZERO, z, x);
        square(&mut m, "wall.bmp", Vec3::ZERO, x, y);
        square(&mut m, "roof.bmp", y, z, x);
        square(&mut m, "ceiling.bmp", Vec3::Y * 2.0, x, z);
        let a = areas("sceneryobjects/hh", &m);
        let of = |n: &str| a[&("sceneryobjects/hh".to_string(), n.to_string())];
        assert_eq!(of("road"), Vec3::new(100.0, 100.0, 100.0));
        assert_eq!(of("roof"), Vec3::new(0.0, 100.0, 100.0));
        for n in ["wall", "ceiling"] {
            assert_eq!(of(n), Vec3::new(0.0, 0.0, 100.0), "{n}");
        }
    }

    #[test]
    fn a_texture_is_ground_in_every_season_and_a_splines_always() {
        let g = Ground([("sceneryobjects/hh".into(), "road".into())].into());
        assert!(g.has("Sceneryobjects/HH/texture/Road.dds"));
        assert!(g.has("Sceneryobjects/HH/texture/WinterSnow/road.bmp"));
        assert!(!g.has("Sceneryobjects/HH/texture/house.bmp"));
        assert!(!g.has("Sceneryobjects/Other/texture/road.bmp"));
        assert!(g.has("Splines/HH/texture/house.bmp"));
    }
}
