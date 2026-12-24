//! The ground of crossings whose textures have names that say nothing.

use super::{class_by_color, inside_ring, mean_rgba, water_name};
use glam::{Vec2, Vec3};
use omsi_map::layers;
use omsi_sim::traffic::{LaneBuilder, LaneKind};
use std::path::{Path, PathBuf};

pub(super) type Face = ([Vec3; 3], Option<usize>, [Vec2; 3], usize);

/// Whether a face lies flat near the foot (`foot`) of its model: ground, not a wall or a roof.
pub(super) fn on_the_ground(t: &[Vec3; 3], foot: f32) -> bool {
    let n = (t[1] - t[0]).cross(t[2] - t[0]);
    n.length_squared() >= 1e-6
        && n.z.abs() >= n.length() * 0.5
        && t.iter().all(|p| p.z <= foot + 1.5)
}

/// The class of the ground faces of a crossing whose texture's name says nothing, a texture at
/// a time: road where a car lane runs over one of its faces, else green or paved by its colour.
pub(super) fn class_unnamed_ground(
    sco: &omsi_scenery::sco::SceneryObject,
    tris: &mut [Face],
    texs: &[String],
    dirs: &[PathBuf],
    foot: f32,
) {
    let dirs: Vec<&Path> = dirs.iter().map(PathBuf::as_path).collect();
    let lanes: Vec<Vec2> = sco
        .paths
        .iter()
        .filter(|p| p.kind == 0 && p.end[2] > 0.01)
        .flat_map(|p| {
            LaneBuilder::arc_with_gradients(
                Vec3::from(p.start).as_dvec3(),
                p.end[0] as f64,
                p.end[2] as f64,
                p.end[1] as f64,
                0.0,
                0.0,
                LaneKind::Street,
                p.width,
            )
            .points
        })
        .map(|p| p.truncate().as_vec2())
        .collect();
    for (slot, texture) in texs.iter().enumerate() {
        if texture.trim().is_empty() || water_name(texture) {
            continue;
        }
        let mut faces = tris
            .iter_mut()
            .filter(|(t, class, _, s)| *s == slot && class.is_none() && on_the_ground(t, foot))
            .peekable();
        if faces.peek().is_none() {
            continue;
        }
        let faces: Vec<&mut Face> = faces.collect();
        let driven = faces.iter().any(|(t, ..)| {
            let ring = t.map(|p| p.truncate());
            lanes.iter().any(|p| inside_ring(*p, &ring))
        });
        let class = if driven {
            layers::PAVE_ROAD
        } else {
            match mean_rgba(texture, &dirs) {
                // (a marking or a grating laid over the ground is not the ground)
                Some(c) if c.w < 0.5 => continue,
                Some(c) => match class_by_color(c.truncate()) {
                    layers::LAND_GRASS | layers::LAND_FOREST => layers::PAVE_GREEN,
                    _ => layers::PAVE_AREA,
                },
                None => continue,
            }
        };
        for f in faces {
            f.1 = Some(class);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crossings_ground_of_an_unknown_texture_is_road_green_or_paved() {
        let root = std::env::temp_dir().join(format!("openomsi-mapgen-{}", std::process::id()));
        let dir = root.join("Sceneryobjects/Rio");
        std::fs::create_dir_all(dir.join("texture")).unwrap();
        let square = |x: f32, slot: usize| {
            let p = |x: f32, y: f32| Vec3::new(x, y, 0.0);
            [
                [p(x, 0.0), p(x + 10.0, 0.0), p(x + 10.0, 10.0)],
                [p(x, 0.0), p(x + 10.0, 10.0), p(x, 10.0)],
            ]
            .map(|t| -> Face { (t, None, [Vec2::ZERO; 3], slot) })
        };
        let picture = |name: &str, px: [u8; 4]| {
            image::RgbaImage::from_pixel(4, 4, image::Rgba(px))
                .save(dir.join("texture").join(name))
                .unwrap();
        };
        picture("rua_01.png", [110, 110, 112, 255]);
        picture("canteiro.png", [70, 130, 50, 255]);
        picture("praca.png", [180, 178, 175, 255]);
        picture("seta.png", [255, 255, 255, 20]);
        let texs = [
            "rua_01.png",
            "canteiro.png",
            "praca.png",
            "seta.png",
            "lost.png",
        ]
        .map(String::from);
        let mut tris: Vec<Face> = (0..5).flat_map(|i| square(i as f32 * 10.0, i)).collect();
        let sco = omsi_scenery::sco::SceneryObject {
            surface: true,
            paths: vec![omsi_scenery::PathDef {
                start: [3.0, 1.0, 0.0],
                end: [0.0, 0.0, 8.0],
                width: 3.0,
                ..Default::default()
            }],
            ..Default::default()
        };
        class_unnamed_ground(&sco, &mut tris, &texs, &[dir.join("texture")], 0.0);
        let classes: Vec<_> = tris.iter().step_by(2).map(|f| f.1).collect();
        std::fs::remove_dir_all(&root).ok();
        assert_eq!(
            classes,
            [
                Some(layers::PAVE_ROAD),
                Some(layers::PAVE_GREEN),
                Some(layers::PAVE_AREA),
                None,
                None
            ]
        );
    }
}
