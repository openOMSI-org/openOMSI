//! The player's bus as a thing in space for the plugins: its size (`bus.body`), what a ray
//! meets of it (`bus.raycast`) and what stands round it (`scene.clearance`).

use crate::App;
use glam::{DVec3, Mat4, Vec3};
use omsi_plugin::{BusBody, BusHit, BusRay};
use omsi_sim::collision::{Obb, strip};
use omsi_sim::people::Place;
use omsi_sim::vehicle::MeshProps;
use omsi_sim::{VehicleInstance, VehicleType};
use std::collections::HashMap;

/// A sphere round each mesh of the bus's sections, so that a ray looks at a few of them only.
#[derive(Default)]
pub(crate) struct Spheres {
    of: Option<u64>,
    round: HashMap<usize, Vec<(Vec3, f32)>>,
}

/// Bit 2 of `[viewpoint]`: seen from inside.
pub(crate) fn drawn_inside(v: &VehicleInstance, i: usize) -> bool {
    let at = v.ty.meshes[i].viewpoint;
    v.mesh_props.get(i).is_some_and(|p| p.visible) && (at == 0 || at & 2 != 0)
}

pub(crate) fn body(app: &App, section: usize) -> Option<BusBody> {
    let v = &app.player.as_ref()?.vehicle;
    let (ty, turned) = match section {
        0 => (&v.ty, false),
        n => {
            let t = v.trailers.get(n - 1)?;
            let apart = (t.body_heading() - t.heading + 180.0).rem_euclid(360.0) - 180.0;
            (&t.ty, apart.abs() > 90.0)
        }
    };
    let [w, l, h, x, y, z] = ty.def.crash_box()?;
    let def = &v.ty.def;
    let seat = (def.cameras_driver.get(def.camera_std)).or(def.cameras_driver.first());
    let eye = seat.filter(|_| section == 0);
    Some(BusBody {
        size: [w, l, h],
        middle: [x, y, z],
        turned,
        eye: eye.map(|c| crate::vr_navigator::driver_origin(c).to_array()),
    })
}

pub(crate) fn raycast(app: &mut App, ray: BusRay) -> Option<BusHit> {
    let p = app.player.as_ref()?;
    let v = &p.vehicle;
    let (ty, moved, shown): (&VehicleType, &[Mat4], &[MeshProps]) = match ray.section {
        0 => (&v.ty, &v.mesh_transforms, &v.mesh_props),
        n => {
            let t = v.trailers.get(n - 1)?;
            (&t.ty, &t.mesh_transforms, &t.mesh_props)
        }
    };
    let spheres = &mut app.gfx.plugin_drawn.rays;
    if spheres.of != Some(p.uid) {
        spheres.of = Some(p.uid);
        spheres.round.clear();
    }
    let round = spheres.round.entry(ray.section).or_insert_with(|| {
        (ty.meshes.iter())
            .map(|m| omsi_geometry::bounding_sphere(&m.data.positions))
            .collect()
    });
    let (o, d) = (Vec3::from(ray.from), Vec3::from(ray.dir).try_normalize()?);
    let mut best: Option<BusHit> = None;
    for (i, m) in ty.meshes.iter().enumerate() {
        let glass = || (ty.model.meshes[m.def_index].materials.iter()).any(|m| m.alpha == 2);
        let hidden = shown.get(i).is_some_and(|p| !p.visible);
        if hidden
            || (ray.inside && ray.section == 0 && !drawn_inside(v, i))
            || (!ray.glass && glass())
        {
            continue;
        }
        let back = moved.get(i).copied().unwrap_or(Mat4::IDENTITY).inverse();
        let (lo, ld) = (back.transform_point3(o), back.transform_vector3(d));
        let scale = ld.length();
        let Some(&(middle, r)) = round.get(i).filter(|_| scale > 1e-6) else {
            continue;
        };
        if !omsi_geometry::ray_near_sphere(lo, ld / scale, middle, r) {
            continue;
        }
        let Some(hit) = omsi_geometry::ray_mesh_hit(lo, ld, &m.data, &Mat4::IDENTITY) else {
            continue;
        };
        if hit.t > best.map_or(ray.max, |b| b.distance) {
            continue;
        }
        let [a, b, c] = [0, 1, 2].map(|k| m.data.positions[m.data.indices[hit.index + k] as usize]);
        let out = back.transpose().transform_vector3((b - a).cross(c - a));
        let out = out.normalize_or(-d);
        best = Some(BusHit {
            distance: hit.t,
            mesh: i,
            normal: (if out.dot(d) > 0.0 { -out } else { out }).to_array(),
        });
    }
    best
}

pub(crate) fn clearance(
    app: &App,
    from: [f64; 3],
    heading: f64,
    reach: f64,
    [width, height]: [f64; 2],
) -> Option<f64> {
    let from = DVec3::from_array(from);
    let strip = strip::ahead(from, heading, reach, width, height);
    let mut found: Vec<Obb> = Vec::new();
    if let Some(p) = app.player.as_ref() {
        let v = &p.vehicle;
        if let Some(w) = &v.collision {
            found = w.obstacles_near(&strip);
            found.retain(|o| o.id < 0 || !v.knocked.contains(&o.id));
        }
        found.extend(&v.peers.boxes);
    }
    if let Some(t) = &app.session.traffic {
        found.extend(t.boxes(from, reach + 30.0));
    }
    if let Some(h) = &app.session.humans {
        let near = (h.sim.people.iter())
            .filter(|h| matches!(h.place, Place::Ground))
            .filter(|h| h.position.distance(from) < reach + width);
        found.extend(near.map(|h| Obb {
            z1: h.position.z + 1.7,
            ..Obb::point(h.position, 0.25)
        }));
    }
    strip::first(&strip, &found)
}
