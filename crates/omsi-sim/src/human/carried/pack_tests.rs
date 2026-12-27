use super::*;
use crate::human::carried::umbrella::tests::somebody;
use crate::human::carried::{Piece, model};
use crate::human::tests::mesh_on;
use glam::Vec2;

fn bare() -> HumanType {
    std::sync::Arc::into_inner(somebody().ty).unwrap()
}

/// A figure whose trunk is a tube round the spine, `deep` front to back.
fn figure(deep: f32) -> HumanType {
    let mut ty = bare();
    let rig = &ty.rig;
    let (mut points, mut tris) = (Vec::new(), Vec::new());
    const ROUND: u32 = 24;
    let (low, high) = (rig.hip[1].z - 0.1, rig.shoulder[1].z + 0.03);
    for row in 0..=1 {
        for k in 0..ROUND {
            let a = k as f32 / ROUND as f32 * 2.0 * PI;
            let z = if row == 0 { low } else { high };
            let at = Vec2::new(a.cos() * 0.19, a.sin() * deep);
            points.push(at.extend(z) + Vec3::Y * rig.waist.y);
        }
    }
    let top = points.len() as u32;
    points.push(Vec3::new(0.0, rig.waist.y, high));
    for k in 0..ROUND {
        let (a, b) = (k, (k + 1) % ROUND);
        tris.extend([a, b, b + ROUND, a, b + ROUND, a + ROUND]);
        tris.extend([a + ROUND, b + ROUND, top]);
    }
    ty.meshes = vec![mesh_on(MAIN, points, tris)];
    ty
}

#[test]
fn a_pack_lies_on_the_back_of_whoever_wears_it() {
    for deep in [0.1, 0.16] {
        let ty = figure(deep);
        let fit = fit(&ty);
        let back = fit.at.transform_point3(Vec3::ZERO).y - (ty.rig.waist.y - deep);
        assert!((-0.005..0.02).contains(&back), "{back} m off the back");
        let top = fit.at.transform_point3(Vec3::Z * TOP).z - ty.rig.shoulder[1].z;
        assert!(top.abs() < 0.05, "its top {top} m over the shoulders");
        let belly = ty.rig.waist.y + deep - ty.rig.hip[1].y;
        assert!((fit.belly - belly).abs() < 0.01);
        // the straps go over the clothes, from behind to in front of the chest
        let y = || fit.straps.positions.iter().map(|p| p.y - ty.rig.waist.y);
        assert!(
            y().fold(0.0, f32::max) > deep * 0.8,
            "in front of the chest"
        );
        for p in &fit.straps.positions {
            let out = Vec2::new(p.x / 0.19, (p.y - ty.rig.waist.y) / deep).length();
            let over = p.z > ty.rig.shoulder[1].z + 0.02;
            assert!(over || out > 0.9, "a strap inside the body at {p}");
        }
    }
}

#[test]
fn a_figure_without_a_mesh_has_a_pack_too() {
    let fit = fit(&bare());
    assert!(fit.at.is_finite() && fit.belly > 0.0);
    assert!(fit.straps.indices.is_empty());
}

#[test]
fn the_games_packs_come_without_their_straps() {
    for m in model::load(Piece::Backpack) {
        let straps = m.straps.expect("straps of its own");
        assert!(m.mesh.positions.iter().all(|p| p.y <= AHEAD));
        assert!(straps.positions.iter().any(|p| p.x < -0.05));
        assert!(straps.positions.iter().any(|p| p.x > 0.05));
        assert_eq!(
            straps.ranges.len(),
            m.mesh.ranges.len(),
            "one set of materials"
        );
    }
}

/// Looking at one slice of the trunk finds what looking at all of it does.
#[test]
fn a_slice_of_the_trunk_misses_nothing() {
    let ty = figure(0.13);
    let sliced = Trunk::of(&ty);
    let all: Vec<u32> = (0..sliced.tris.len() as u32).collect();
    let whole = Trunk {
        tris: sliced.tris.clone(),
        slices: SLICES.map(|n| vec![all.clone(); n]),
    };
    let mut hits = 0;
    for k in 0..200 {
        let a = k as f32 * 0.37;
        let z = ty.rig.hip[1].z + (k % 40) as f32 * 0.013;
        let from = Vec3::new((k % 9) as f32 * 0.02 - 0.08, ty.rig.waist.y, z);
        for way in [
            Vec3::new(a.sin(), a.cos(), 0.0),
            Vec3::new(0.0, a.cos(), a.sin()),
        ] {
            assert_eq!(sliced.out(from, way), whole.out(from, way), "{from} {way}");
            hits += whole.out(from, way).is_some() as usize;
        }
    }
    assert!(hits > 200, "{hits}");
}
