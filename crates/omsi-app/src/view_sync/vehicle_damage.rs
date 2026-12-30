//! Collision damage on a vehicle instance, from the hits the simulation recorded: cracks
//! over its broken glass, scratches over its paint (overlays lying on its meshes), dents
//! in its body and panes fallen out (copies of its own meshes). The shapes themselves are
//! `omsi_geometry::damage`'s.
use crate::scene::*;
use omsi_geometry::damage::{self as shape, Glass};
use omsi_render::{Renderer, Scene};
use omsi_sim::vehicle::{BodyMark, BrokenGlass};
use omsi_sim::view_events::{CarLooks, FrameSnapshot, PartFrame};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

/// What a frame of the game gives to new damage: a crash's marks come over a few frames.
pub const DAMAGE_BUDGET: Duration = Duration::from_millis(2);

/// Draw all the damage `vehicle` took since, on its `render` and its coupled `parts`'.
pub fn sync_vehicle_damage(
    renderer: &Renderer,
    scene: &mut Scene,
    vehicle: &mut omsi_sim::VehicleInstance,
    render: &mut VehicleRender,
    parts: &mut [VehicleRender],
) {
    sync_vehicle_damage_within(renderer, scene, vehicle, render, parts, Duration::MAX);
}

/// As [`sync_vehicle_damage`]; past `budget` the rest waits for the next call.
pub fn sync_vehicle_damage_within(
    renderer: &Renderer,
    scene: &mut Scene,
    vehicle: &mut omsi_sim::VehicleInstance,
    render: &mut VehicleRender,
    parts: &mut [VehicleRender],
    budget: Duration,
) {
    let start = Instant::now();
    let mut renders: Vec<&mut VehicleRender> = std::iter::once(render)
        .chain(parts.iter_mut().take(vehicle.trailers.len()))
        .collect();
    for (part, render) in renders.iter().enumerate() {
        let position = vehicle.part_body(part).1;
        place_cracks(renderer, scene, render, position, |m| {
            vehicle.part_mesh_transform(part, m)
        });
    }
    let mut broken = vec![Vec::new(); renders.len()];
    while let Some((part, glass)) = vehicle.next_broken_glass() {
        if let Some(broken) = broken.get_mut(part) {
            broken.push(glass);
        }
    }
    for ((part, render), broken) in renders.iter_mut().enumerate().zip(broken) {
        let (ty, position) = vehicle.part_body(part);
        let local = |glass: &BrokenGlass| vehicle.part_mesh_transform(part, glass.mesh);
        if budget == Duration::MAX {
            for glass in &broken {
                add_crack(renderer, scene, render, ty, position, glass, local(glass));
            }
            continue;
        }
        if !broken.is_empty() {
            render
                .breaking
                .push(break_aside(renderer, ty.clone(), broken));
        }
        while let Some(pane) = next_made(&mut render.breaking) {
            let local = local(&pane.glass);
            put_crack(renderer, scene, render, ty, position, pane, local);
        }
    }
    // (a pane has to be cracked before it falls)
    if renders.iter().any(|r| !r.breaking.is_empty()) {
        return;
    }
    while let Some((part, mark)) = vehicle.next_body_mark() {
        let Some(render) = renders.get_mut(part) else {
            continue;
        };
        let local = |m: usize| vehicle.part_mesh_transform(part, m);
        let (ty, position) = vehicle.part_body(part);
        add_mark(renderer, scene, render, ty, position, &mark, local);
        // (another one like it has to fit too)
        if start.elapsed() * 2 >= budget {
            return;
        }
    }
}

/// Draw the damage part `index` of an AI vehicle took, as the snapshot has it.
pub(crate) fn sync_part_damage(
    renderer: &Renderer,
    scene: &mut Scene,
    snap: &FrameSnapshot,
    looks: &CarLooks,
    index: usize,
    part: &PartFrame,
    render: &mut VehicleRender,
) {
    let meshes = snap.meshes(part);
    let local = |m: usize| meshes.get(m).map_or(glam::Mat4::IDENTITY, |f| f.local);
    place_cracks(renderer, scene, render, part.position, local);
    for (_, glass, local) in looks.cracks.iter().filter(|c| c.0 == index) {
        add_crack(
            renderer,
            scene,
            render,
            &part.ty,
            part.position,
            glass,
            *local,
        );
    }
    for (_, mark) in looks.marks.iter().filter(|m| m.0 == index) {
        add_mark(
            renderer,
            scene,
            render,
            &part.ty,
            part.position,
            mark,
            local,
        );
    }
}

/// The overlays a vehicle has (cracks, scratches), where its meshes are (`local`: a mesh's
/// transform relative to `position`) and shown with them.
pub(crate) fn place_cracks(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &VehicleRender,
    position: glam::DVec3,
    local: impl Fn(usize) -> glam::Mat4,
) {
    for &(mesh, instance, _) in &render.glass_cracks {
        renderer.set_transform(scene, instance, position, local(mesh));
        // shown with the mesh it lies on: a bus's inner and outer window meshes (one for the
        // cab view, one for outside) both crack, and drawn always, both crack stars showed
        let visible = render
            .instances
            .get(mesh)
            .is_none_or(|&i| scene.instances[i].visible);
        // (an overlay has three or four materials: their alpha is copied onto the stack, not
        // into a fresh vector for every overlay of every car each frame)
        let own = &scene.instances[instance].slot_alpha;
        let mut buf = [1.0f32; 4];
        if own.len() <= buf.len() {
            let n = own.len();
            buf[..n].copy_from_slice(own);
            renderer.set_params(scene, instance, &buf[..n], visible, &[]);
        } else {
            let alpha = own.clone();
            renderer.set_params(scene, instance, &alpha, visible, &[]);
        }
    }
}

/// An overlay's materials (`omsi_geometry::damage`'s slots: dark, bright, frost, rub),
/// lit as the surface they lie on: a crack shows by the light it scatters, and drawn unlit
/// its pale lines glowed at night.
fn overlay_materials<const N: usize>(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &mut VehicleRender,
    colors: [[f32; 4]; N],
) -> Vec<omsi_render::MaterialId> {
    let mats: Vec<_> = colors
        .into_iter()
        .map(|c| renderer.add_material(scene, None, omsi_render::AlphaMode::Blend, c, false))
        .collect();
    render.own_materials.extend(mats.iter().copied());
    mats
}

/// Broken tempered glass, slot by slot: the crumbs' faces catch the light all over, a light
/// haze that is laid twice where the pane has an inner and an outer mesh.
const TEMPERED: [[f32; 4]; 4] = [
    [0.07, 0.12, 0.12, 0.7],
    [0.84, 0.93, 0.93, 0.75],
    [0.8, 0.88, 0.88, 0.12],
    [0.88, 0.95, 0.95, 0.17],
];

/// A pane of mesh `glass.mesh` broken at `glass.point` (in the mesh's frame): its crack
/// overlay made (`local`: the mesh's transform relative to `position`).
pub(crate) fn add_crack(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &mut VehicleRender,
    ty: &omsi_sim::VehicleType,
    position: glam::DVec3,
    glass: &BrokenGlass,
    local: glam::Mat4,
) {
    let Some(pane) = omsi_scene::gpu_mesh_of(ty, glass.mesh) else {
        return;
    };
    if let Some(cracks) = cracks_of(&renderer.device, &renderer.queue, &pane, glass) {
        let pane = BreakingPane {
            glass: *glass,
            cracks,
            rim: None,
        };
        put_crack(renderer, scene, render, ty, position, pane, local);
    }
}

fn cracks_of(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pane: &omsi_geometry::MeshData,
    glass: &BrokenGlass,
) -> Option<omsi_render::PreparedMesh> {
    let data = shape::glass_crack_mesh(pane, glass.seed, glass.point, glass.energy, glass.glass);
    (!data.indices.is_empty()).then(|| omsi_render::prepare_mesh(device, queue, &data))
}

/// The panes `broken` in one blow made on a thread of their own: the pool may be busy with the map.
fn break_aside(
    renderer: &Renderer,
    ty: std::sync::Arc<omsi_sim::VehicleType>,
    broken: Vec<BrokenGlass>,
) -> Receiver<BreakingPane> {
    let (made, breaking) = std::sync::mpsc::channel();
    let (device, queue) = (renderer.device.clone(), renderer.queue.clone());
    std::thread::spawn(move || {
        for glass in broken {
            let Some(pane) = omsi_scene::gpu_mesh_of(&ty, glass.mesh) else {
                continue;
            };
            let Some(cracks) = cracks_of(&device, &queue, &pane, &glass) else {
                continue;
            };
            let rim = (glass.glass == Glass::Tempered).then(|| {
                let rim = rim_of(&pane, glass.mesh, glass.point);
                omsi_render::prepare_mesh(&device, &queue, &rim)
            });
            if made.send(BreakingPane { glass, cracks, rim }).is_err() {
                return;
            }
        }
    });
    breaking
}

/// The next of what the threads made so far; those with nothing left to come are dropped.
fn next_made<T>(breaking: &mut Vec<Receiver<T>>) -> Option<T> {
    while let Some(first) = breaking.first() {
        match first.try_recv() {
            Ok(made) => return Some(made),
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => drop(breaking.remove(0)),
        }
    }
    None
}

fn put_crack(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &mut VehicleRender,
    ty: &omsi_sim::VehicleType,
    position: glam::DVec3,
    pane: BreakingPane,
    local: glam::Mat4,
) {
    let glass = &pane.glass;
    if already_broken(render, ty, glass) {
        return;
    }
    let colors = match glass.glass {
        Glass::Laminated => [
            [0.05, 0.075, 0.08, 0.85],
            [0.85, 0.92, 0.93, 0.8],
            [0.88, 0.92, 0.93, 0.6],
            [0.86, 0.91, 0.92, 0.16],
        ],
        Glass::Tempered => TEMPERED,
    };
    let mats = overlay_materials(renderer, scene, render, colors);
    let id = renderer.add_prepared_mesh(scene, pane.cracks);
    let instance = renderer.add_instance(scene, id, position, local, mats);
    render.glass_cracks.push((glass.mesh, instance, id));
    render.broken_panes.push((instance, glass.point, pane.rim));
}

/// Whether the pane `glass` is about has fallen out, or (an AI vehicle's, whose panes the
/// simulation cannot tell apart) is cracked.
fn already_broken(render: &VehicleRender, ty: &omsi_sim::VehicleType, glass: &BrokenGlass) -> bool {
    let mut before = (render.glass_cracks.iter())
        .filter(|c| c.0 == glass.mesh)
        .filter_map(|c| render.broken_panes.iter().find(|p| p.0 == c.1))
        .peekable();
    if before.peek().is_none() {
        return false;
    }
    let Some(whole) = omsi_scene::gpu_mesh_of(ty, glass.mesh) else {
        return false;
    };
    let island = shape::pane_island(&whole, glass.point);
    let current = render.damaged.iter().find(|(m, _, _)| *m == glass.mesh);
    current.is_some_and(|(_, _, now)| shape::without_pane(now, &whole, &island).is_none())
        || ty.mesh_dropped(glass.mesh) && before.any(|p| shape::pane_island(&whole, p.1) == island)
}

/// What a vehicle's body took: a dent, a scratch, a pane fallen out, or all of it mended.
#[allow(clippy::too_many_arguments)]
pub(crate) fn add_mark(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &mut VehicleRender,
    ty: &omsi_sim::VehicleType,
    position: glam::DVec3,
    mark: &BodyMark,
    local: impl Fn(usize) -> glam::Mat4,
) {
    match mark {
        BodyMark::Dent(d) => {
            add_dent(renderer, scene, render, ty, d);
        }
        BodyMark::Scratch(s) => {
            // (on the body as it is now: a dented panel is scratched where it was pushed to)
            let dented = render.damaged.iter().find(|(m, _, _)| *m == s.mesh);
            let fresh = match dented {
                Some((_, _, data)) => shape::scratch_mesh(data, &s.scratch),
                None => match ty.mesh_data(s.mesh) {
                    Some(data) => shape::scratch_mesh(&data, &s.scratch),
                    None => return,
                },
            };
            add_to_layer(
                renderer,
                scene,
                render,
                position,
                s.mesh,
                fresh,
                local(s.mesh),
            );
        }
        BodyMark::Scuff(s) => {
            // (kept: a rubbing wheel takes a scuff every few frames, and its file is large)
            if render.wheels.iter().all(|(m, _)| *m != s.mesh)
                && let Some(data) = ty.mesh_data(s.mesh)
            {
                render.wheels.push((s.mesh, data.into_owned()));
            }
            if let Some((_, wheel)) = render.wheels.iter().find(|(m, _)| *m == s.mesh) {
                let fresh = shape::scuff_mesh(wheel, &s.scuff);
                add_to_layer(
                    renderer,
                    scene,
                    render,
                    position,
                    s.mesh,
                    fresh,
                    local(s.mesh),
                );
            }
        }
        BodyMark::PaneLost { mesh, point } => lose_pane(renderer, scene, render, ty, *mesh, *point),
        BodyMark::Repaired => repair(renderer, scene, render),
    }
}

/// `data` dented, the faces of the slots `glass` left as they are at `rest`. Whether it
/// changed.
fn dent_body(
    data: &mut omsi_geometry::MeshData,
    rest: &omsi_geometry::MeshData,
    glass: &[u32],
    dent: &shape::Dent,
) -> bool {
    // (all of it fell out: see `nothing`)
    if data.positions.len() != rest.positions.len() {
        return false;
    }
    let bent = shape::apply_dent(data, Some(rest), dent);
    for &(first, count, _) in rest.ranges.iter().filter(|r| glass.contains(&r.2)) {
        for &i in &rest.indices[first as usize..(first + count) as usize] {
            data.positions[i as usize] = rest.positions[i as usize];
            data.normals[i as usize] = rest.normals[i as usize];
        }
    }
    bent
}

/// A dent in mesh `d.mesh`, which is drawn from a copy of this vehicle's own from the first
/// dent that moves any of it.
fn add_dent(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &mut VehicleRender,
    ty: &omsi_sim::VehicleType,
    d: &omsi_sim::vehicle::VehicleDent,
) {
    if ty.meshes.get(d.mesh).is_none_or(|m| !m.skin.is_empty()) {
        return;
    }
    // (as the first upload had it: the glass keeps its snow's coordinates in metres)
    let Some(rest) = omsi_scene::gpu_mesh_of(ty, d.mesh) else {
        return;
    };
    // (the glass of a door breaks but does not bend: its cracks lie on it)
    let glass = ty.glass_slots(d.mesh).unwrap_or_default();
    let dent = |data: &mut omsi_geometry::MeshData| dent_body(data, &rest, &glass, &d.dent);
    if let Some((_, id, data)) = render.damaged.iter_mut().find(|(m, _, _)| *m == d.mesh) {
        if dent(data) {
            renderer.update_mesh(scene, *id, &data.positions, &data.normals, &data.uvs);
        }
        return;
    }
    let Some(&instance) = render.instances.get(d.mesh) else {
        return;
    };
    let mut data = rest.clone();
    if !dent(&mut data) {
        return;
    }
    let original = scene.instances[instance].mesh;
    render.damage_originals.push((d.mesh, original));
    let id = renderer.add_mesh(scene, &data);
    renderer.set_instance_mesh(scene, instance, id);
    render.damaged.push((d.mesh, id, data));
}

/// A scratch or a scuff (`fresh`) added to the scratch layer of mesh `mesh` (one overlay a
/// mesh, made anew with each scratch it takes).
fn add_to_layer(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &mut VehicleRender,
    position: glam::DVec3,
    mesh: usize,
    mut fresh: omsi_geometry::MeshData,
    local: glam::Mat4,
) {
    if fresh.indices.is_empty() {
        return;
    }
    let layer = render.glass_cracks.iter().position(|&(m, instance, _)| {
        m == mesh && render.scratch_layers.iter().any(|(i, _)| *i == instance)
    });
    match layer {
        Some(k) => {
            let (_, instance, old) = render.glass_cracks[k];
            let Some(data) = render
                .scratch_layers
                .iter_mut()
                .find(|(i, _)| *i == instance)
                .map(|(_, d)| d)
            else {
                return;
            };
            // (a layer grown past what is worth drawing takes no more)
            if data.positions.len() > 120_000 {
                return;
            }
            append(data, &fresh);
            let id = renderer.add_mesh(scene, data);
            renderer.set_instance_mesh(scene, instance, id);
            renderer.free_mesh(scene, old);
            render.glass_cracks[k].2 = id;
        }
        None => {
            // gouged paint, bare metal, the scuffed band round them, the dark rub mark
            let mut colors = [
                [0.11, 0.1, 0.09, 0.85],
                [0.74, 0.74, 0.72, 0.92],
                [0.5, 0.49, 0.47, 0.3],
                [0.045, 0.042, 0.038, 0.13],
            ];
            // (linear light: the paint's pale band is near white on black rubber)
            if render.wheels.iter().any(|(m, _)| *m == mesh) {
                colors[1] = [0.32, 0.32, 0.31, 0.7];
                colors[2] = [0.18, 0.175, 0.16, 0.36];
            }
            let mats = overlay_materials(renderer, scene, render, colors);
            // (an instance keeps the slots of its first mesh: a later scratch may need them all)
            for slot in 0..colors.len() as u32 {
                if fresh.ranges.iter().all(|r| r.2 != slot) {
                    let first = fresh.indices.len() as u32;
                    fresh.indices.extend([0; 3]);
                    fresh.ranges.push((first, 3, slot));
                }
            }
            let id = renderer.add_mesh(scene, &fresh);
            let instance = renderer.add_instance(scene, id, position, local, mats);
            render.glass_cracks.push((mesh, instance, id));
            render.scratch_layers.push((instance, fresh));
        }
    }
}

/// `more`'s faces added to `mesh`, slot by slot.
fn append(mesh: &mut omsi_geometry::MeshData, more: &omsi_geometry::MeshData) {
    let mut by_slot: Vec<(u32, Vec<u32>)> = Vec::new();
    let mut take = |m: &omsi_geometry::MeshData, base: u32| {
        for &(first, count, slot) in &m.ranges {
            let list = match by_slot.iter_mut().find(|(s, _)| *s == slot) {
                Some((_, l)) => l,
                None => {
                    by_slot.push((slot, Vec::new()));
                    &mut by_slot.last_mut().expect("just pushed").1
                }
            };
            let range = first as usize..(first + count) as usize;
            list.extend(m.indices[range].iter().map(|i| i + base));
        }
    };
    take(mesh, 0);
    take(more, mesh.positions.len() as u32);
    mesh.positions.extend_from_slice(&more.positions);
    mesh.normals.extend_from_slice(&more.normals);
    mesh.uvs.extend_from_slice(&more.uvs);
    by_slot.sort_by_key(|(s, _)| *s);
    mesh.indices.clear();
    mesh.ranges.clear();
    for (slot, list) in by_slot {
        let first = mesh.indices.len() as u32;
        mesh.ranges.push((first, list.len() as u32, slot));
        mesh.indices.extend(list);
    }
}

/// Nothing to draw: one triangle of no size.
fn nothing() -> omsi_geometry::MeshData {
    omsi_geometry::MeshData {
        positions: vec![glam::Vec3::ZERO; 3],
        normals: vec![glam::Vec3::Z; 3],
        uvs: vec![glam::Vec2::ZERO; 3],
        ranges: vec![(0, 3, 0)],
        indices: vec![0, 1, 2],
        one_sided: false,
    }
}

fn rim_of(
    pane: &omsi_geometry::MeshData,
    mesh: usize,
    point: glam::Vec3,
) -> omsi_geometry::MeshData {
    let rim = shape::glass_rim_mesh(pane, mesh as u32, point);
    if rim.indices.is_empty() {
        nothing()
    } else {
        rim
    }
}

/// A shattered pane fell out: the pane of mesh `mesh` round `point` (the mesh's frame) is
/// not drawn any more and its cracks give way to the crumbs left round the frame; the
/// mesh's other windows stay.
fn lose_pane(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &mut VehicleRender,
    ty: &omsi_sim::VehicleType,
    mesh: usize,
    point: glam::Vec3,
) {
    let Some(&instance) = render.instances.get(mesh) else {
        return;
    };
    let Some(whole) = omsi_scene::gpu_mesh_of(ty, mesh) else {
        return;
    };
    let damaged = render.damaged.iter().find(|(m, _, _)| *m == mesh);
    let current = damaged.map_or(&whole, |(_, _, data)| data);
    let island = shape::pane_island(&whole, point);
    let Some(mut left) = shape::without_pane(current, &whole, &island) else {
        return;
    };
    if left.indices.is_empty() {
        left = nothing();
    }
    let id = renderer.add_mesh(scene, &left);
    match render.damaged.iter().position(|(m, _, _)| *m == mesh) {
        Some(k) => {
            let old = render.damaged[k].1;
            renderer.set_instance_mesh(scene, instance, id);
            renderer.free_mesh(scene, old);
            render.damaged[k] = (mesh, id, left);
        }
        None => {
            let original = scene.instances[instance].mesh;
            render.damage_originals.push((mesh, original));
            renderer.set_instance_mesh(scene, instance, id);
            render.damaged.push((mesh, id, left));
        }
    }
    // its cracks: of this mesh's broken panes, those where it was hit
    let pane = (render.glass_cracks.iter().enumerate())
        .filter(|(_, c)| c.0 == mesh)
        .filter_map(|(k, c)| {
            let (_, at, _) = render.broken_panes.iter().find(|p| p.0 == c.1)?;
            Some((at.distance_squared(point), k))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, k)) = pane {
        let (_, crack, old) = render.glass_cracks[k];
        let made = render.broken_panes.iter_mut().find(|p| p.0 == crack);
        let id = match made.and_then(|p| p.2.take()) {
            Some(rim) => renderer.add_prepared_mesh(scene, rim),
            None => renderer.add_mesh(scene, &rim_of(&whole, mesh, point)),
        };
        renderer.set_instance_mesh(scene, crack, id);
        renderer.free_mesh(scene, old);
        render.glass_cracks[k].2 = id;
    }
}

/// Everything mended: the model's own meshes drawn again and the overlays gone.
fn repair(renderer: &Renderer, scene: &mut Scene, render: &mut VehicleRender) {
    for (mesh, original) in std::mem::take(&mut render.damage_originals) {
        let Some(&instance) = render.instances.get(mesh) else {
            continue;
        };
        renderer.set_instance_mesh(scene, instance, original);
        if let Some(k) = render.damaged.iter().position(|(m, _, _)| *m == mesh) {
            let (_, id, _) = render.damaged.remove(k);
            renderer.free_mesh(scene, id);
        }
    }
    for (_, instance, mesh) in std::mem::take(&mut render.glass_cracks) {
        let materials = scene.instances[instance].materials.clone();
        render.own_materials.retain(|m| !materials.contains(m));
        renderer.remove_instance(scene, instance);
        renderer.free_mesh(scene, mesh);
    }
    render.scratch_layers.clear();
    render.broken_panes.clear();
    render.breaking.clear();
}

pub(crate) fn carry_damage(
    renderer: &Renderer,
    scene: &mut Scene,
    from: &mut VehicleRender,
    to: &mut VehicleRender,
) {
    for (mesh, id, data) in std::mem::take(&mut from.damaged) {
        match to.instances.get(mesh) {
            Some(&instance) => {
                renderer.set_instance_mesh(scene, instance, id);
                to.damaged.push((mesh, id, data));
                if let Some(k) = from.damage_originals.iter().position(|(m, _)| *m == mesh) {
                    to.damage_originals.push(from.damage_originals.remove(k));
                }
            }
            None => from.damaged.push((mesh, id, data)),
        }
    }
    for crack in std::mem::take(&mut from.glass_cracks) {
        let materials = &scene.instances[crack.1].materials;
        from.own_materials.retain(|m| !materials.contains(m));
        to.own_materials.extend(materials.iter().copied());
        to.glass_cracks.push(crack);
    }
    to.scratch_layers.append(&mut from.scratch_layers);
    to.broken_panes.append(&mut from.broken_panes);
    to.breaking.append(&mut from.breaking);
}

#[cfg(test)]
mod vehicle_damage_tests {
    use super::*;

    #[test]
    fn a_door_bends_round_its_glass_and_once_all_of_it_fell_out_no_more() {
        let quad = |x: f32| [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)].map(|(y, z)| glam::vec3(x, y, z));
        let door = omsi_geometry::MeshData {
            positions: [quad(0.0), quad(0.01)].concat(),
            normals: vec![glam::Vec3::X; 6],
            uvs: vec![glam::Vec2::ZERO; 6],
            ranges: vec![(0, 3, 0), (3, 3, 1)],
            indices: (0..6).collect(),
            one_sided: false,
        };
        let dent = shape::Dent {
            point: glam::vec3(0.0, 0.3, 0.3),
            push: -glam::Vec3::X,
            depth: 0.2,
            radius: 2.0,
            max_depth: 0.5,
            seed: 1,
            keep: None,
        };
        let mut data = door.clone();
        assert!(dent_body(&mut data, &door, &[1], &dent));
        assert_ne!(data.positions[..3], door.positions[..3]);
        assert_eq!(data.positions[3..], door.positions[3..]);
        assert!(!dent_body(&mut nothing(), &door, &[1], &dent));
    }

    #[test]
    fn what_the_threads_made_comes_in_order_and_the_finished_are_dropped() {
        let (first, a) = std::sync::mpsc::channel();
        let (second, b) = std::sync::mpsc::channel();
        let mut breaking = vec![a, b];
        second.send(3).unwrap();
        assert_eq!(next_made(&mut breaking), None);
        first.send(1).unwrap();
        first.send(2).unwrap();
        drop(first);
        let made: Vec<_> = std::iter::from_fn(|| next_made(&mut breaking)).collect();
        assert_eq!((made, breaking.len()), (vec![1, 2, 3], 1));
        drop(second);
        assert!(next_made(&mut breaking).is_none() && breaking.is_empty());
    }

    #[test]
    fn a_layer_takes_more_faces_slot_by_slot() {
        let tri = |slot: u32, z: f32| omsi_geometry::MeshData {
            positions: vec![glam::Vec3::new(0.0, 0.0, z); 3],
            normals: vec![glam::Vec3::Z; 3],
            uvs: vec![glam::Vec2::ZERO; 3],
            ranges: vec![(0, 3, slot)],
            indices: vec![0, 1, 2],
            one_sided: false,
        };
        let mut layer = tri(1, 0.0);
        append(&mut layer, &tri(0, 1.0));
        append(&mut layer, &tri(1, 2.0));
        assert_eq!(layer.positions.len(), 9);
        assert_eq!(layer.ranges, [(0, 3, 0), (3, 6, 1)]);
        assert_eq!(&layer.indices[..3], &[3, 4, 5]);
        assert_eq!(&layer.indices[3..], &[0, 1, 2, 6, 7, 8]);
    }
}
