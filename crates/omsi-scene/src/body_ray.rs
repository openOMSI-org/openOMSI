//! Rays into the body of a bus: the part a hover names and the nearest part that hides what
//! is behind it.

use crate::camera_util::ray_may_hit;
use glam::{DVec3, Vec3};

/// What a ray meets on the body of the bus, worked out in one pass for the hover: the mesh of
/// the lead section it hits first, by its file's name (no switch), and how far along the ray
/// the nearest opaque part is, coupled sections included (as [`opaque_hit`]). The two were
/// a pass each over every mesh of the bus, one after the other, on the same ray.
pub fn body_under(
    vehicle: &omsi_sim::VehicleInstance,
    origin: DVec3,
    dir: Vec3,
) -> (Option<(String, bool)>, Option<f32>) {
    let o = (origin - vehicle.position).as_vec3();
    let mut part: Option<(f32, usize)> = None;
    let mut opaque = f32::INFINITY;
    for (i, vm) in vehicle.ty.meshes.iter().enumerate() {
        if !vehicle.mesh_props[i].visible {
            continue;
        }
        let xf = vehicle.mesh_local_transform(i);
        if !ray_may_hit(&vehicle.ty, i, &xf, o, dir, 0.0) {
            continue;
        }
        let Some(t) = omsi_geometry::ray_mesh(o, dir, &vm.data, &xf) else {
            continue;
        };
        if part.is_none_or(|(best, _)| t < best) {
            part = Some((t, i));
        }
        if t > 0.02 && t < opaque && !mesh_is_glass(&vehicle.ty, i) {
            opaque = t;
        }
    }
    for tr in &vehicle.trailers {
        let xf_of = |i| tr.mesh_local_transform(i);
        opaque = opaque.min(opaque_in(
            &tr.ty,
            &tr.mesh_props,
            tr.position,
            xf_of,
            origin,
            dir,
        ));
    }
    let part = part.map(|(_, i)| (mesh_name(&vehicle.ty, i), false));
    (part, opaque.is_finite().then_some(opaque))
}

/// How far along a ray the nearest opaque (not glass) part of the bus is, its coupled
/// sections included.
pub fn opaque_hit(vehicle: &omsi_sim::VehicleInstance, origin: DVec3, dir: Vec3) -> Option<f32> {
    let xf_of = |i| vehicle.mesh_local_transform(i);
    let mut t = opaque_in(
        &vehicle.ty,
        &vehicle.mesh_props,
        vehicle.position,
        xf_of,
        origin,
        dir,
    );
    for tr in &vehicle.trailers {
        let xf_of = |i| tr.mesh_local_transform(i);
        t = t.min(opaque_in(
            &tr.ty,
            &tr.mesh_props,
            tr.position,
            xf_of,
            origin,
            dir,
        ));
    }
    t.is_finite().then_some(t)
}

/// The same for one section standing at `position` (infinite: none). Whether a mesh is glass
/// is asked only of those the ray may hit.
fn opaque_in(
    ty: &omsi_sim::VehicleType,
    props: &[omsi_sim::vehicle::MeshProps],
    position: DVec3,
    xf_of: impl Fn(usize) -> glam::Mat4,
    origin: DVec3,
    dir: Vec3,
) -> f32 {
    let o = (origin - position).as_vec3();
    let mut nearest = f32::INFINITY;
    for (i, vm) in ty.meshes.iter().enumerate() {
        if !props[i].visible {
            continue;
        }
        let xf = xf_of(i);
        if !ray_may_hit(ty, i, &xf, o, dir, 0.0) || mesh_is_glass(ty, i) {
            continue;
        }
        if let Some(t) = omsi_geometry::ray_mesh(o, dir, &vm.data, &xf).filter(|&t| t > 0.02) {
            nearest = nearest.min(t);
        }
    }
    nearest
}

/// Whether mesh `i` of a body is glass (windows, windscreen): by its file's name, or a
/// material drawn see-through. (The name is compared without a lower-case copy of it: the
/// hover made one for every mesh of the bus each time.)
pub fn mesh_is_glass(ty: &omsi_sim::VehicleType, i: usize) -> bool {
    let def = &ty.model.meshes[ty.meshes[i].def_index];
    let file = def.file.as_bytes();
    let named = |word: &str| {
        file.windows(word.len())
            .any(|w| w.eq_ignore_ascii_case(word.as_bytes()))
    };
    named("glas")
        || named("scheibe")
        || named("window")
        || named("fenster")
        || def.materials.iter().any(|m| m.alpha == 2)
}

/// Mesh `i` of a body by its file's name, as the HUD shows a part that is no switch.
fn mesh_name(ty: &omsi_sim::VehicleType, i: usize) -> String {
    let def = &ty.model.meshes[ty.meshes[i].def_index];
    std::path::Path::new(&def.file.replace('\\', "/"))
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| def.file.clone())
}
