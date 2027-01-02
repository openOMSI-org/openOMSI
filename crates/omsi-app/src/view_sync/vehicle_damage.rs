//! Collision damage on a vehicle instance, from the hits the simulation recorded: cracks
//! over its broken glass, scratches over its paint (overlays lying on its meshes), dents
//! in its body and panes fallen out (copies of its own meshes). The shapes themselves are
//! `omsi_geometry::damage`'s.
use crate::scene::*;
use omsi_geometry::damage::{self as shape, Glass};
use omsi_render::{Renderer, Scene};
use omsi_sim::VehicleType;
use omsi_sim::vehicle::{BodyMark, BrokenGlass, VehicleDent};
use omsi_sim::view_events::{CarLooks, FrameSnapshot, PartFrame};
use std::sync::Arc;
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
    while let Some((part, glass)) = vehicle.next_broken_glass() {
        if let Some(render) = renders.get_mut(part) {
            break_pane(render, glass);
        }
    }
    while let Some((part, mark)) = vehicle.next_body_mark() {
        if let Some(render) = renders.get_mut(part) {
            render.waiting.push_back(mark);
        }
    }
    for (part, render) in renders.iter_mut().enumerate() {
        let local = |m: usize| vehicle.part_mesh_transform(part, m);
        let (ty, position) = vehicle.part_body(part);
        draw_marks(renderer, scene, render, ty, position, local, start, budget);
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
    for (_, glass, _) in looks.cracks.iter().filter(|c| c.0 == index) {
        break_pane(render, *glass);
    }
    let marks = looks.marks.iter().filter(|m| m.0 == index);
    render.waiting.extend(marks.map(|(_, mark)| *mark));
    // (its panes come one a frame, and its dents after them)
    if looks.cracks.is_empty() {
        let (start, budget) = (Instant::now(), DAMAGE_BUDGET);
        draw_marks(
            renderer,
            scene,
            render,
            &part.ty,
            part.position,
            local,
            start,
            budget,
        );
    }
}

/// Draw what `render` has waiting, the slow work on threads of its own: a blow's dents first,
/// then the cracks and scratches on the body as they bent it. Past `budget` from `start` the
/// rest waits for the next call; without a limit all of it is done here and now.
#[allow(clippy::too_many_arguments)]
fn draw_marks(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &mut VehicleRender,
    ty: &Arc<VehicleType>,
    position: glam::DVec3,
    local: impl Fn(usize) -> glam::Mat4,
    start: Instant,
    budget: Duration,
) {
    let aside = budget != Duration::MAX;
    loop {
        take_laid(renderer, scene, render, position, &local);
        if !take_bent(renderer, scene, render) {
            break;
        }
        let dents = |m: &&BodyMark| matches!(m, BodyMark::Dent(_));
        let dents = render.waiting.iter().take_while(dents).count();
        if dents > 0 {
            // (what is being laid would miss this blow)
            if !render.breaking.is_empty() {
                break;
            }
            bend(renderer, render, ty, dents, aside);
            continue;
        }
        let Some(mark) = render.waiting.pop_front() else {
            lay_marks(renderer, render, ty, aside);
            break;
        };
        // (what a pane leaves in its frame is made from the whole pane)
        if matches!(mark, BodyMark::PaneLost { mesh, .. } if render.stale_marks.contains(&mesh)) {
            lay_marks(renderer, render, ty, aside);
        }
        add_mark(renderer, scene, render, ty, position, &mark, &local);
        // (another one like it has to fit too)
        if start.elapsed() * 2 >= budget {
            break;
        }
    }
    take_laid(renderer, scene, render, position, &local);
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

/// A pane broke: its cracks are laid by the next [`lay_marks`].
fn break_pane(render: &mut VehicleRender, glass: BrokenGlass) {
    render.broken_panes.push(BrokenPane {
        glass,
        cracks: None,
        rim: None,
        fallen: false,
    });
    lay_anew(render, glass.mesh);
}

fn lay_anew(render: &mut VehicleRender, mesh: usize) {
    if !render.stale_marks.contains(&mesh) {
        render.stale_marks.push(mesh);
    }
}

/// The marks to lay on one mesh.
struct Laying {
    mesh: usize,
    /// The mesh as it was before the blows and as they bent it, when they did.
    bent: Option<(omsi_geometry::MeshData, omsi_geometry::MeshData)>,
    panes: Vec<BrokenGlass>,
    scratches: Vec<shape::Scratch>,
}

/// Lay the cracks and scratches of the meshes that changed, on a thread of their own if
/// `aside` (the pool may be busy with the map).
fn lay_marks(renderer: &Renderer, render: &mut VehicleRender, ty: &Arc<VehicleType>, aside: bool) {
    let stale = std::mem::take(&mut render.stale_marks);
    let work: Vec<Laying> = (stale.into_iter())
        .map(|mesh| {
            let now = render.damaged.iter().find(|(m, _, _)| *m == mesh);
            let moved = render.bent.iter().find(|(m, _)| *m == mesh);
            let panes = render.broken_panes.iter().filter(|p| !p.fallen);
            let layer = scratch_layer(render, mesh);
            Laying {
                mesh,
                bent: now.map(|(_, _, now)| {
                    let moved = moved.map_or(&[][..], |(_, moved)| moved);
                    (shape::unbent(now, moved), now.clone())
                }),
                panes: panes.map(|p| p.glass).filter(|g| g.mesh == mesh).collect(),
                scratches: layer.map_or_else(Vec::new, |k| render.scratch_layers[k].2.clone()),
            }
        })
        .collect();
    if work.is_empty() {
        return;
    }
    let (made, breaking) = std::sync::mpsc::channel();
    let (device, queue, ty) = (renderer.device.clone(), renderer.queue.clone(), ty.clone());
    let lay = move || {
        for l in &work {
            lay_on_mesh(&device, &queue, &ty, l, |mark| made.send(mark).is_ok());
        }
    };
    if aside {
        std::thread::spawn(lay);
    } else {
        lay();
    }
    render.breaking.push(breaking);
}

fn lay_on_mesh(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    ty: &VehicleType,
    laying: &Laying,
    put: impl Fn(LaidMark) -> bool,
) {
    let whole = match &laying.bent {
        None => omsi_scene::gpu_mesh_of(ty, laying.mesh),
        // (an AI vehicle's panes, which the simulation cannot tell apart, are told apart here)
        Some(_) => None,
    };
    let Some((rest, now)) = (laying.bent.as_ref())
        .map(|(rest, now)| (rest, Some(now)))
        .or(whole.as_ref().map(|whole| (whole, None)))
    else {
        return;
    };
    let mut islands = Vec::new();
    for &glass in &laying.panes {
        let twice = ty.mesh_dropped(glass.mesh) && {
            let island = shape::pane_island(rest, glass.point);
            let twice = islands.contains(&island);
            islands.push(island);
            twice
        };
        let cracks = (!twice)
            .then(|| {
                shape::glass_crack_mesh(
                    rest,
                    now,
                    glass.seed,
                    glass.point,
                    glass.energy,
                    glass.glass,
                )
            })
            .filter(|data| !data.indices.is_empty());
        let rim = (cracks.is_some() && glass.glass == Glass::Tempered)
            .then(|| shape::glass_rim_mesh(rest, now, glass.mesh as u32, glass.point));
        let cracks = cracks.map(|data| omsi_render::prepare_mesh(device, queue, &data));
        if !put(LaidMark::Cracks { glass, cracks, rim }) {
            return;
        }
    }
    if laying.scratches.is_empty() {
        return;
    }
    let mut layer = omsi_geometry::MeshData::default();
    for s in &laying.scratches {
        append(&mut layer, &shape::scratch_mesh(now.unwrap_or(rest), s));
    }
    fill_slots(&mut layer);
    put(LaidMark::Scratches {
        mesh: laying.mesh,
        count: laying.scratches.len(),
        prepared: omsi_render::prepare_mesh(device, queue, &layer),
        layer,
    });
}

/// Put in place what the threads laid so far.
fn take_laid(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &mut VehicleRender,
    position: glam::DVec3,
    local: impl Fn(usize) -> glam::Mat4,
) {
    while let Some(mark) = next_made(&mut render.breaking) {
        match mark {
            LaidMark::Cracks { glass, cracks, rim } => {
                let local = local(glass.mesh);
                put_cracks(renderer, scene, render, position, local, glass, cracks, rim);
            }
            LaidMark::Scratches {
                mesh,
                count,
                layer,
                prepared,
            } => {
                let Some(k) = scratch_layer(render, mesh) else {
                    continue;
                };
                // (scratched again meanwhile)
                if render.scratch_layers[k].2.len() != count {
                    lay_anew(render, mesh);
                    continue;
                }
                render.scratch_layers[k].1 = layer;
                let instance = render.scratch_layers[k].0;
                let id = renderer.add_prepared_mesh(scene, prepared);
                change_overlay(renderer, scene, render, instance, id);
            }
        }
    }
}

/// Draw the overlay `instance` with mesh `id` from now on.
fn change_overlay(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &mut VehicleRender,
    instance: usize,
    id: omsi_render::MeshId,
) {
    if let Some(overlay) = render.glass_cracks.iter_mut().find(|c| c.1 == instance) {
        renderer.set_instance_mesh(scene, instance, id);
        renderer.free_mesh(scene, std::mem::replace(&mut overlay.2, id));
    }
}

fn scratch_layer(render: &VehicleRender, mesh: usize) -> Option<usize> {
    let on_mesh = |instance| (render.glass_cracks.iter()).any(|c| c.0 == mesh && c.1 == instance);
    (render.scratch_layers.iter()).position(|(instance, _, _)| on_mesh(*instance))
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

#[allow(clippy::too_many_arguments)]
fn put_cracks(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &mut VehicleRender,
    position: glam::DVec3,
    local: glam::Mat4,
    glass: BrokenGlass,
    cracks: Option<omsi_render::PreparedMesh>,
    rim: Option<omsi_geometry::MeshData>,
) {
    let Some(k) = (render.broken_panes.iter()).position(|p| p.glass == glass) else {
        return;
    };
    let Some(cracks) = cracks else {
        if render.broken_panes[k].cracks.is_none() {
            render.broken_panes.remove(k);
        }
        return;
    };
    render.broken_panes[k].rim = rim;
    // (it fell meanwhile: what is left of it is drawn)
    let left = &render.broken_panes[k];
    let id = match left.rim.as_ref().filter(|_| left.fallen) {
        Some(rim) => renderer.add_mesh(scene, rim),
        None => renderer.add_prepared_mesh(scene, cracks),
    };
    if let Some(instance) = render.broken_panes[k].cracks {
        return change_overlay(renderer, scene, render, instance, id);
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
    let instance = renderer.add_instance(scene, id, position, local, mats);
    render.glass_cracks.push((glass.mesh, instance, id));
    render.broken_panes[k].cracks = Some(instance);
}

/// What a vehicle's body took: a scratch, a pane fallen out, or all of it mended.
#[allow(clippy::too_many_arguments)]
pub(crate) fn add_mark(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &mut VehicleRender,
    ty: &Arc<VehicleType>,
    position: glam::DVec3,
    mark: &BodyMark,
    local: impl Fn(usize) -> glam::Mat4,
) {
    match mark {
        // (bent all together: see `bend`)
        BodyMark::Dent(_) => {}
        BodyMark::Scratch(s) => {
            // (on the body as it is now: a dented panel is scratched where it was pushed to;
            // the next dent in it lays them anew)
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
            if let Some(k) = scratch_layer(render, s.mesh) {
                render.scratch_layers[k].2.push(s.scratch);
            }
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

/// The dents one mesh takes, and what of it is bent already.
struct Bending {
    dents: Vec<VehicleDent>,
    own: Option<(omsi_geometry::MeshData, Vec<glam::Vec3>)>,
    rims: Vec<(BrokenGlass, omsi_geometry::MeshData)>,
    bent: Option<BentMesh>,
}

/// Push the first `count` marks waiting, all of them dents, into the meshes they are for. Those
/// are drawn from copies of this vehicle's own from the first dent that moves any of them.
fn bend(
    renderer: &Renderer,
    render: &mut VehicleRender,
    ty: &Arc<VehicleType>,
    count: usize,
    aside: bool,
) {
    let mut work: Vec<Bending> = Vec::new();
    for mark in render.waiting.drain(..count) {
        let BodyMark::Dent(d) = mark else {
            continue;
        };
        if ty.meshes.get(d.mesh).is_none_or(|m| !m.skin.is_empty()) {
            continue;
        }
        if let Some(b) = work.iter_mut().find(|b| b.dents[0].mesh == d.mesh) {
            b.dents.push(d);
            continue;
        }
        let own = render.damaged.iter().find(|(m, _, _)| *m == d.mesh);
        let moved = render.bent.iter().find(|(m, _)| *m == d.mesh);
        let moved = moved.map_or_else(Vec::new, |(_, moved)| moved.clone());
        let fallen = (render.broken_panes.iter()).filter(|p| p.glass.mesh == d.mesh && p.fallen);
        work.push(Bending {
            dents: vec![d],
            own: own.map(|(_, _, data)| (data.clone(), moved)),
            rims: fallen
                .filter_map(|p| Some((p.glass, p.rim.clone()?)))
                .collect(),
            bent: None,
        });
    }
    let (made, bending) = std::sync::mpsc::channel();
    let (device, queue, ty) = (renderer.device.clone(), renderer.queue.clone(), ty.clone());
    let bend = move || {
        omsi_cfg::par::frame_each(&mut work, 2, |b| {
            b.bent = bend_mesh(&device, &queue, &ty, b)
        });
        let _ = made.send(work.into_iter().filter_map(|b| b.bent).collect());
    };
    if aside {
        std::thread::spawn(bend);
    } else {
        bend();
    }
    render.bending = Some(bending);
}

fn bend_mesh(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    ty: &VehicleType,
    bending: &mut Bending,
) -> Option<BentMesh> {
    let mesh = bending.dents[0].mesh;
    let (mut data, mut moved) = match bending.own.take() {
        Some(own) => own,
        // (as the first upload had it: the glass keeps its snow's coordinates in metres)
        None => (omsi_scene::gpu_mesh_of(ty, mesh)?, Vec::new()),
    };
    // (all of it fell out: see `nothing`)
    if data.indices == [0, 1, 2] {
        return None;
    }
    let glass = match ty.glass_slots(mesh) {
        _ if bending.dents[0].glass => data.ranges.iter().map(|r| r.2).collect(),
        slots => slots.unwrap_or_default(),
    };
    let mut changed = false;
    for d in &bending.dents {
        changed |= shape::apply_dent(&mut data, &mut moved, &d.dent, &glass);
        for (_, rim) in &mut bending.rims {
            shape::apply_dent(rim, &mut Vec::new(), &d.dent, &[]);
        }
    }
    let prepare = |data: &_| omsi_render::prepare_mesh(device, queue, data);
    changed.then(|| BentMesh {
        mesh,
        prepared: prepare(&data),
        data,
        moved,
        rims: (bending.rims.drain(..))
            .map(|(glass, rim)| (glass, prepare(&rim), rim))
            .map(|(glass, prepared, rim)| (glass, rim, prepared))
            .collect(),
    })
}

/// Draw the meshes the dents bent. False while they are still being bent.
fn take_bent(renderer: &Renderer, scene: &mut Scene, render: &mut VehicleRender) -> bool {
    let bent = match render.bending.as_ref().map(Receiver::try_recv) {
        None => return true,
        Some(Err(TryRecvError::Empty)) => return false,
        Some(bent) => bent.unwrap_or_default(),
    };
    render.bending = None;
    for b in bent {
        let Some(&instance) = render.instances.get(b.mesh) else {
            continue;
        };
        let id = renderer.add_prepared_mesh(scene, b.prepared);
        let old = scene.instances[instance].mesh;
        renderer.set_instance_mesh(scene, instance, id);
        match render.damaged.iter_mut().find(|(m, _, _)| *m == b.mesh) {
            Some(own) => {
                renderer.free_mesh(scene, own.1);
                *own = (b.mesh, id, b.data);
            }
            None => {
                render.damage_originals.push((b.mesh, old));
                render.damaged.push((b.mesh, id, b.data));
            }
        }
        render.bent.retain(|(m, _)| *m != b.mesh);
        render.bent.push((b.mesh, b.moved));
        for (glass, rim, prepared) in b.rims {
            let pane = (render.broken_panes.iter_mut()).find(|p| p.glass == glass);
            if let Some(instance) = pane.and_then(|p| {
                p.rim = Some(rim);
                p.cracks
            }) {
                let id = renderer.add_prepared_mesh(scene, prepared);
                change_overlay(renderer, scene, render, instance, id);
            }
        }
        let cracked = (render.broken_panes.iter()).any(|p| p.glass.mesh == b.mesh && !p.fallen);
        if cracked || scratch_layer(render, b.mesh).is_some() {
            lay_anew(render, b.mesh);
        }
    }
    true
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
    match scratch_layer(render, mesh) {
        Some(k) => {
            let (instance, data, _) = &mut render.scratch_layers[k];
            // (a layer grown past what is worth drawing takes no more)
            if data.positions.len() > 120_000 {
                return;
            }
            append(data, &fresh);
            let (instance, id) = (*instance, renderer.add_mesh(scene, data));
            change_overlay(renderer, scene, render, instance, id);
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
            fill_slots(&mut fresh);
            let id = renderer.add_mesh(scene, &fresh);
            let instance = renderer.add_instance(scene, id, position, local, mats);
            render.glass_cracks.push((mesh, instance, id));
            render.scratch_layers.push((instance, fresh, Vec::new()));
        }
    }
}

/// A face of no size for each of an overlay's slots that has none.
fn fill_slots(overlay: &mut omsi_geometry::MeshData) {
    if overlay.positions.is_empty() {
        *overlay = nothing();
    }
    for slot in 0..4 {
        if overlay.ranges.iter().all(|r| r.2 != slot) {
            let first = overlay.indices.len() as u32;
            overlay.indices.extend([0; 3]);
            overlay.ranges.push((first, 3, slot));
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

/// A shattered pane fell out: the pane of mesh `mesh` round `point` (the mesh's frame) is
/// not drawn any more and its cracks give way to the crumbs left round the frame; the
/// mesh's other windows stay.
fn lose_pane(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &mut VehicleRender,
    ty: &VehicleType,
    mesh: usize,
    point: glam::Vec3,
) {
    let Some(&instance) = render.instances.get(mesh) else {
        return;
    };
    // its cracks: of this mesh's broken panes, those where it was hit
    let pane = (render.broken_panes.iter().enumerate())
        .filter(|(_, p)| p.glass.mesh == mesh)
        .map(|(k, p)| (p.glass.point.distance_squared(point), k))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, k)| k);
    if pane.is_some_and(|k| std::mem::replace(&mut render.broken_panes[k].fallen, true)) {
        return;
    }
    let damaged = render.damaged.iter().find(|(m, _, _)| *m == mesh);
    let moved = render.bent.iter().find(|(m, _)| *m == mesh);
    let left = match damaged {
        Some((_, _, now)) => {
            let whole = shape::unbent(now, moved.map_or(&[], |(_, moved)| moved));
            shape::without_pane(now, &whole, &shape::pane_island(&whole, point))
        }
        None => omsi_scene::gpu_mesh_of(ty, mesh).and_then(|whole| {
            shape::without_pane(&whole, &whole, &shape::pane_island(&whole, point))
        }),
    };
    let Some(mut left) = left else {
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
    // (a scratch over the pane goes with it)
    if scratch_layer(render, mesh).is_some() {
        lay_anew(render, mesh);
    }
    let Some(pane) = pane.map(|k| &render.broken_panes[k]) else {
        return;
    };
    if let (Some(instance), Some(rim)) = (pane.cracks, &pane.rim) {
        let id = renderer.add_mesh(scene, rim);
        change_overlay(renderer, scene, render, instance, id);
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
    render.stale_marks.clear();
    render.bent.clear();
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
    to.waiting.append(&mut from.waiting);
    to.bending = from.bending.take();
    to.stale_marks.append(&mut from.stale_marks);
    to.bent.append(&mut from.bent);
    to.breaking.append(&mut from.breaking);
}

#[cfg(test)]
mod vehicle_damage_tests {
    use super::*;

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
