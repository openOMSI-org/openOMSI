//! Collision damage on a vehicle instance, from the hits the simulation recorded: cracks
//! over its broken glass, scratches over its paint (overlays lying on its meshes), dents
//! in its body and panes fallen out (copies of its own meshes). The shapes themselves are
//! `omsi_geometry::damage`'s.
use crate::scene::*;
use omsi_geometry::damage::{self as shape, Glass};
use omsi_render::{MeshId, PreparedMesh, Renderer, Scene};
use omsi_scene::body_damage::{
    Blow, MeshDone, MeshKind, MeshWork, PaneNow, Rub, ScratchLayer, Shaped, make_all, next_work,
};
use omsi_sim::VehicleType;
use omsi_sim::vehicle::{BodyMark, BrokenGlass};
use omsi_sim::view_events::{CarLooks, FrameSnapshot, PartFrame};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::TryRecvError;

/// Draw all the damage `vehicle` took since, on its `render` and its coupled `parts`'.
/// `aside`: worked out on a thread and drawn by a later call.
pub fn sync_vehicle_damage(
    renderer: &Renderer,
    scene: &mut Scene,
    vehicle: &mut omsi_sim::VehicleInstance,
    render: &mut VehicleRender,
    parts: &mut [VehicleRender],
    aside: bool,
) {
    let mut renders: Vec<&mut VehicleRender> = std::iter::once(render)
        .chain(parts.iter_mut().take(vehicle.trailers.len()))
        .collect();
    while let Some((part, glass)) = vehicle.next_broken_glass() {
        if let Some(render) = renders.get_mut(part) {
            render.waiting.push_back(Blow::Glass(glass));
        }
    }
    while let Some((part, mark)) = vehicle.next_body_mark() {
        if let Some(render) = renders.get_mut(part) {
            render.waiting.push_back(Blow::Mark(mark));
        }
    }
    for (part, render) in renders.iter_mut().enumerate() {
        let local = |m: usize| vehicle.part_mesh_transform(part, m);
        let (ty, position) = vehicle.part_body(part);
        place_cracks(renderer, scene, render, position, local);
        draw_damage(renderer, scene, render, ty, position, local, aside);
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
    let panes = looks.cracks.iter().filter(|c| c.0 == index);
    render.waiting.extend(panes.map(|c| Blow::Glass(c.1)));
    let marks = looks.marks.iter().filter(|m| m.0 == index);
    render.waiting.extend(marks.map(|m| Blow::Mark(m.1)));
    // (its panes come one a frame, and its dents after them)
    if looks.cracks.is_empty() {
        draw_damage(
            renderer,
            scene,
            render,
            &part.ty,
            part.position,
            local,
            true,
        );
    }
}

/// Draw what `render` has waiting. `aside`: on a thread, one piece of work after the other, so
/// that each starts from the body the last one left.
fn draw_damage(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &mut VehicleRender,
    ty: &Arc<VehicleType>,
    position: glam::DVec3,
    local: impl Fn(usize) -> glam::Mat4,
    aside: bool,
) {
    loop {
        match render.working.as_ref().map(|w| w.try_recv()) {
            Some(Err(TryRecvError::Empty)) => return,
            Some(Ok(done)) => {
                for done in done {
                    draw_mesh(renderer, scene, render, ty, position, &local, done);
                }
            }
            Some(Err(TryRecvError::Disconnected)) | None => {}
        }
        render.working = None;
        if let Some(Blow::Mark(BodyMark::Repaired)) = render.waiting.front() {
            render.waiting.pop_front();
            repair(renderer, scene, render);
            continue;
        }
        if render.waiting.is_empty() {
            return;
        }
        let turn = Turn::take();
        if aside && turn.is_none() {
            return;
        }
        let kind = |mesh: usize| ty.meshes.get(mesh).map(|_| MeshKind::of(ty, mesh));
        let works = next_work(render, kind);
        let (made, working) = std::sync::mpsc::channel();
        let (device, queue, ty) = (renderer.device.clone(), renderer.queue.clone(), ty.clone());
        let make = move || {
            let _turn = turn;
            let _ = made.send(make_all(&ty, &device, &queue, works));
        };
        render.working = Some(working);
        if aside {
            std::thread::spawn(make);
            return;
        }
        make();
    }
}

/// One of the vehicles whose damage is worked out at the same time: in a pile-up the others
/// wait.
struct Turn;

static AT_WORK: AtomicUsize = AtomicUsize::new(0);

impl Turn {
    fn take() -> Option<Turn> {
        let more = |n| (n < 2).then_some(n + 1);
        (AT_WORK
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, more)
            .ok())
        .map(|_| Turn)
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        AT_WORK.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Draw mesh `done.work.mesh` as the blows left it.
fn draw_mesh(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &mut VehicleRender,
    ty: &VehicleType,
    position: glam::DVec3,
    local: &impl Fn(usize) -> glam::Mat4,
    mut done: MeshDone,
) {
    // (a plugin changed it meanwhile: the blow goes on from there)
    if !done.work.fits(render) {
        let mut work: MeshWork = done.work;
        work.look_at(render);
        let again = make_all(ty, &renderer.device, &renderer.queue, vec![work]);
        let Some(again) = again.into_iter().next() else {
            return;
        };
        done = again;
    }
    let mesh = done.work.mesh;
    let Shaped {
        body,
        panes,
        layer,
        wheel,
    } = done.shaped;
    if let (Some((data, moved)), Some(prepared), Some(&instance)) =
        (body, done.body, render.instances.get(mesh))
    {
        let id = renderer.add_prepared_mesh(scene, prepared);
        let old = scene.instances[instance].mesh;
        renderer.set_instance_mesh(scene, instance, id);
        match render.damaged.iter_mut().find(|d| d.0 == mesh) {
            Some(own) => {
                renderer.free_mesh(scene, own.1);
                *own = (mesh, id, Arc::new(data));
            }
            None => {
                render.damage_originals.push((mesh, old));
                render.damaged.push((mesh, id, Arc::new(data)));
            }
        }
        render.bent.retain(|(m, _)| *m != mesh);
        render.bent.push((mesh, Arc::new(moved)));
    }
    let transform = local(mesh);
    for ((glass, pane), prepared) in panes.into_iter().zip(done.panes) {
        put_pane(
            renderer, scene, render, position, transform, glass, pane, prepared,
        );
    }
    if let (Some((data, rubs)), Some(prepared)) = (layer, done.layer) {
        put_layer(
            renderer, scene, render, position, transform, mesh, prepared, data, rubs,
        );
    }
    render.wheels.extend(wheel.map(|wheel| (mesh, wheel)));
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

/// Draw the overlay `instance` with mesh `id` from now on.
fn change_overlay(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &mut VehicleRender,
    instance: usize,
    id: MeshId,
) {
    if let Some(overlay) = render.glass_cracks.iter_mut().find(|c| c.1 == instance) {
        renderer.set_instance_mesh(scene, instance, id);
        renderer.free_mesh(scene, std::mem::replace(&mut overlay.2, id));
    }
}

/// The cracks or the rim of a broken pane.
#[allow(clippy::too_many_arguments)]
fn put_pane(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &mut VehicleRender,
    position: glam::DVec3,
    local: glam::Mat4,
    glass: BrokenGlass,
    now: PaneNow,
    prepared: Option<PreparedMesh>,
) {
    let Some(k) = (render.broken_panes.iter()).position(|p| p.glass == glass) else {
        return;
    };
    let pane = &mut render.broken_panes[k];
    match now {
        PaneNow::Cracks(_) => {}
        PaneNow::Rim(rim) => (pane.rim, pane.fallen) = (Some(Arc::new(rim)), true),
        PaneNow::Gone => pane.fallen = true,
        PaneNow::Same if pane.overlay.is_none() => {
            render.broken_panes.remove(k);
        }
        PaneNow::Same => {}
    }
    let Some(prepared) = prepared else {
        return;
    };
    let id = renderer.add_prepared_mesh(scene, prepared);
    if let Some(instance) = render.broken_panes[k].overlay {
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
    render.broken_panes[k].overlay = Some(instance);
}

/// The scratches and scuffs of mesh `mesh`, one overlay a mesh.
#[allow(clippy::too_many_arguments)]
fn put_layer(
    renderer: &Renderer,
    scene: &mut Scene,
    render: &mut VehicleRender,
    position: glam::DVec3,
    local: glam::Mat4,
    mesh: usize,
    prepared: PreparedMesh,
    data: omsi_geometry::MeshData,
    rubs: Vec<Rub>,
) {
    let id = renderer.add_prepared_mesh(scene, prepared);
    let (data, rubs) = (Arc::new(data), Arc::new(rubs));
    if let Some(layer) = render.scratch_layers.iter_mut().find(|l| l.mesh == mesh) {
        (layer.data, layer.rubs) = (data, rubs);
        let instance = layer.instance;
        return change_overlay(renderer, scene, render, instance, id);
    }
    // gouged paint, bare metal, the scuffed band round them, the dark rub mark
    let mut colors = [
        [0.11, 0.1, 0.09, 0.85],
        [0.74, 0.74, 0.72, 0.92],
        [0.5, 0.49, 0.47, 0.3],
        [0.045, 0.042, 0.038, 0.13],
    ];
    // (linear light: the paint's pale band is near white on black rubber)
    if rubs.iter().any(|r| matches!(r, Rub::Scuff(_))) {
        colors[1] = [0.32, 0.32, 0.31, 0.7];
        colors[2] = [0.18, 0.175, 0.16, 0.36];
    }
    let mats = overlay_materials(renderer, scene, render, colors);
    let instance = renderer.add_instance(scene, id, position, local, mats);
    render.glass_cracks.push((mesh, instance, id));
    render.scratch_layers.push(ScratchLayer {
        mesh,
        instance,
        data,
        rubs,
    });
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
    // (a mesh a plugin made keeps its own shape)
    for (mesh, moved) in std::mem::take(&mut render.bent) {
        let own = render.damaged.iter_mut().find(|d| d.0 == mesh);
        if let (Some(own), Some(&instance)) = (own, render.instances.get(mesh)) {
            own.2 = Arc::new(shape::unbent(&own.2, &moved));
            let id = renderer.add_mesh(scene, &own.2);
            renderer.set_instance_mesh(scene, instance, id);
            renderer.free_mesh(scene, std::mem::replace(&mut own.1, id));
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
    to.working = from.working.take();
    to.bent.append(&mut from.bent);
}
