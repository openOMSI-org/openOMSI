//! Money on the cash desk, drawn: the coins a passenger pays with and the change the driver
//! hands out (which coins, and where each lies, is omsi-sim's `people::money`).

use crate::World;
use glam::{DVec3, Mat4, Vec2, Vec3};
use omsi_geometry::{MeshData, mesh_from_o3d};
use omsi_render::{AlphaMode, MaterialId, MeshId, Renderer, Scene, TextureId};
use omsi_sim::VehicleInstance;
use std::path::{Path, PathBuf};

pub use omsi_sim::people::Money;
use omsi_sim::people::card_payment::CARD;

struct DeskTicket {
    instance: usize,
    ticket_type: usize,
    local: Mat4,
    parent: Option<String>,
    layer: u32,
}

/// The mesh and materials of a coin or note, made the first time it is put down.
fn mesh(
    m: &mut Money,
    world: &World,
    renderer: &Renderer,
    scene: &mut Scene,
    coin: usize,
) -> Option<(MeshId, Vec<MaterialId>)> {
    if let Some(c) = m.meshes.get(&coin) {
        return Some(c.clone());
    }
    if coin == CARD {
        let card = card(renderer, scene);
        m.meshes.insert(coin, card.clone());
        return Some(card);
    }
    let c = m.currency.as_ref()?;
    let n = c.coins.len();
    let file = if coin < n {
        c.coins.get(coin)?.0.clone()
    } else {
        c.bills.get(coin - n)?.0.clone()
    };
    let o3d = omsi_o3d::load_mesh(&omsi_cfg::resolve_path(&m.dir, &file))
        .map_err(|e| log::warn!("{e}"))
        .ok()?;
    let dirs = [
        m.dir.clone(),
        omsi_cfg::resolve_path(&world.root, "Texture"),
    ];
    let dirs_ref: Vec<&Path> = dirs.iter().map(|p| p.as_path()).collect();
    let mats: Vec<MaterialId> = o3d
        .materials
        .iter()
        .map(|mat| {
            let tex = omsi_texture::find_texture(&mat.texture, &dirs_ref)
                .and_then(|p| world.textures.get_gpu_fast(&p))
                .map(|(img, _)| renderer.add_texture_data(scene, &img));
            renderer.add_material(scene, tex, AlphaMode::Opaque, [1.0; 4], false)
        })
        .collect();
    let id = renderer.add_mesh(scene, &mesh_from_o3d(&o3d));
    m.meshes.insert(coin, (id, mats.clone()));
    Some((id, mats))
}

/// A bank card's size (m).
const CARD_SIZE: Vec3 = Vec3::new(0.0856, 0.054, 0.0008);

/// A box from `lo` to `hi` added to `mesh` as material `slot`, seen from outside.
fn add_box(mesh: &mut MeshData, lo: Vec3, hi: Vec3, slot: u32) {
    let first = mesh.indices.len() as u32;
    for (axis, up) in [(0, 1), (0, -1), (1, 1), (1, -1), (2, 1), (2, -1)] {
        let base = mesh.positions.len() as u32;
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        let mut normal = Vec3::ZERO;
        normal[axis] = up as f32;
        for (a, b) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
            let mut p = Vec3::ZERO;
            p[axis] = if up > 0 { hi[axis] } else { lo[axis] };
            p[u] = if a == 0 { lo[u] } else { hi[u] };
            p[v] = if b == 0 { lo[v] } else { hi[v] };
            mesh.positions.push(p);
            mesh.normals.push(normal);
            mesh.uvs.push(Vec2::ZERO);
        }
        let turn: [u32; 6] = if up > 0 {
            [0, 1, 2, 0, 2, 3]
        } else {
            [0, 2, 1, 0, 3, 2]
        };
        mesh.indices.extend(turn.map(|i| base + i));
    }
    let count = mesh.indices.len() as u32 - first;
    mesh.ranges.push((first, count, slot));
}

/// The card a passenger pays with (#3466): dark blue, with its chip and a light stripe.
fn card_mesh() -> MeshData {
    let mut mesh = MeshData::default();
    let half = Vec3::new(CARD_SIZE.x / 2.0, CARD_SIZE.y / 2.0, 0.0);
    let (top, print) = (CARD_SIZE.z, 0.0002);
    let flat = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
    add_box(&mut mesh, -half, half + Vec3::Z * top, 0);
    let chip = flat(-half.x + 0.010, -0.004, top);
    add_box(&mut mesh, chip, chip + flat(0.012, 0.009, print), 1);
    let stripe = flat(-half.x + 0.010, -half.y + 0.008, top);
    add_box(&mut mesh, stripe, stripe + flat(0.040, 0.004, print), 2);
    mesh
}

fn card(renderer: &Renderer, scene: &mut Scene) -> (MeshId, Vec<MaterialId>) {
    let paint = [
        [0.05, 0.12, 0.30, 1.0],
        [0.80, 0.62, 0.25, 1.0],
        [0.75, 0.78, 0.82, 1.0],
    ];
    let mats = paint
        .map(|c| renderer.add_material(scene, None, AlphaMode::Opaque, c, false))
        .to_vec();
    (renderer.add_mesh(scene, &card_mesh()), mats)
}

/// Put coins on a point of the cabin as Omsi.exe does (sub_7e7e08): each one flat at the
/// point's height, somewhere in the variation rectangle and turned at random about the
/// vertical. Nothing is stacked: the coins had been raised 3 mm per coin already lying
/// there, so a driver clicking change built an endless tower on the tray.
/// A point of `[ticket_sale_money_point_2]` / `[ticket_sale_change_point_2]` names the
/// mesh (`parent`, its `[mesh_ident]`) the money lies on: it moves with that mesh - the
/// change tray in a cash desk swinging with the driver's door (#1468).
#[allow(clippy::too_many_arguments)]
pub fn place(
    m: &mut Money,
    world: &World,
    renderer: &Renderer,
    scene: &mut Scene,
    coins: &[usize],
    point: Vec3,
    var: [f32; 2],
    change: bool,
    parent: Option<&str>,
) {
    for coin in coins {
        let Some((id, mats)) = mesh(m, world, renderer, scene, *coin) else {
            continue;
        };
        let local = Money::coin_place(point, var, [m.rand_f(), m.rand_f(), m.rand_f()]);
        let inst = renderer.add_instance(scene, id, DVec3::ZERO, Mat4::IDENTITY, mats);
        m.placed
            .push((inst, local, *coin, change, parent.map(str::to_string)));
    }
}

/// Show the coins lying in the bus where they lie now; the ones taken away hidden.
pub fn sync(m: &mut Money, renderer: &Renderer, scene: &mut Scene, bus: &VehicleInstance) {
    for inst in m.hidden.drain(..) {
        renderer.set_params(scene, inst, &[], false, &[]);
    }
    let rot = bus.body_rotation();
    // lit like the bus's own meshes (`MeshProps::interior`, half the lamp) and its
    // passengers: the full lamp made them glow brighter than the desk they lie on
    let interior = bus.interior_light() * 0.5;
    for (inst, local, _, _, parent) in &m.placed {
        let on = parent
            .as_deref()
            .map(|n| mesh_of(bus, n))
            .unwrap_or(Mat4::IDENTITY);
        renderer.set_transform(scene, *inst, bus.position, rot * on * *local);
        renderer.set_interior(scene, *inst, interior);
    }
}

/// The transform of the bus's mesh named `name` (its `[mesh_ident]`) in the bus frame.
fn mesh_of(bus: &VehicleInstance, name: &str) -> Mat4 {
    let defs = &bus.ty.model.meshes;
    bus.ty
        .meshes
        .iter()
        .rposition(|m| {
            defs.get(m.def_index)
                .and_then(|d| d.mesh_ident.as_deref())
                .is_some_and(|n| n.trim().eq_ignore_ascii_case(name.trim()))
        })
        .and_then(|i| bus.mesh_transforms.get(i).copied())
        .unwrap_or(Mat4::IDENTITY)
}

/// The coin of the change lying on the tray OR coin/bill on the desk a ray from `origin` along `dir` points at
/// (its place in `Money::placed`), the nearest: within 2 cm of a coin's middle, as near
/// as a coin is wide (4 cm for a card). A click on it picks it up again, as in Omsi.exe (#1354, #2399: the
/// coins could not be clicked).
pub fn money_hit(m: &Money, origin: DVec3, dir: Vec3, bus: &VehicleInstance) -> Option<usize> {
    let rot = bus.body_rotation();
    let o = (origin - bus.position).as_vec3();
    let dir = dir.normalize_or_zero();

    m.placed
        .iter()
        .enumerate()
        .filter_map(|(k, (_, local, piece, _, parent))| {
            let near = if *piece == CARD { 0.04 } else { 0.02 };
            let on = parent
                .as_deref()
                .map(|n| mesh_of(bus, n))
                .unwrap_or(Mat4::IDENTITY);

            let c = (rot * on * *local).transform_point3(Vec3::ZERO);
            let t = (c - o).dot(dir);

            (t > 0.0 && t < 3.0 && (o + dir * t).distance(c) < near).then_some((k, t))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|h| h.0)
}

/// The tear-off ticket blocks of a bus without a ticket printer: the ticket pack's
/// `Ticket_<n>_block.o3d` hung on the bus's `[new_attachment]` point n (the stock SD's
/// "ticket block attach points"), moving with the bus. A click on block n tears off a
/// ticket of type n - `GivenTicket` n, as a printer's script hands one over (#1413).
pub struct TicketBlocks {
    /// The bus type and the pack they were made for.
    pub made_for: (PathBuf, PathBuf),
    /// (instance, place in the bus frame, ticket type, the mesh for clicks)
    blocks: Vec<(usize, Mat4, usize, omsi_geometry::MeshData)>,
    /// Individual ticket meshes, by ticket type.
    single_meshes: Vec<(usize, MeshId, Vec<MaterialId>, omsi_geometry::MeshData)>,
    /// Tickets waiting to be placed on the desk.
    pending_tickets: Vec<usize>,
    /// Individual tickets currently on the desk.
    desk_tickets: Vec<DeskTicket>,
    /// Ticket instances waiting to be removed by a mouse click.
    pending_ticket_removals: Vec<usize>,
    /// Made for these blocks alone: they go with them.
    meshes: Vec<MeshId>,
    mats: Vec<MaterialId>,
    textures: Vec<TextureId>,
}

impl TicketBlocks {
    /// Allow photo shutter samples to move the blocks with the bus.
    pub fn instances(&self) -> impl Iterator<Item = usize> + '_ {
        self.blocks
            .iter()
            .map(|b| b.0)
            .chain(self.desk_tickets.iter().map(|t| t.instance))
    }

    pub fn new(
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
        bus: &VehicleInstance,
        pack: &Path,
    ) -> TicketBlocks {
        let dir = pack.parent().map(Path::to_path_buf).unwrap_or_default();
        let mut blocks = Vec::new();
        let mut single_meshes = Vec::new();
        let (mut meshes, mut all_mats, mut textures) = (Vec::new(), Vec::new(), Vec::new());
        for (n, a) in bus.ty.def.attachments.iter().enumerate() {
            let file = dir.join(format!("Ticket_{n}_block.o3d"));
            if !omsi_cfg::vfs::is_file(&file) {
                continue;
            }
            let Ok(m) = omsi_o3d::load_mesh(&file).map_err(|e| log::warn!("{e}")) else {
                continue;
            };
            let dirs = [dir.clone(), omsi_cfg::resolve_path(&world.root, "Texture")];
            let dirs_ref: Vec<&Path> = dirs.iter().map(|p| p.as_path()).collect();
            let mats: Vec<MaterialId> = m
                .materials
                .iter()
                .map(|mat| {
                    let tex = omsi_texture::find_texture(&mat.texture, &dirs_ref)
                        .and_then(|p| world.textures.get_gpu_fast(&p))
                        .map(|(img, _)| renderer.add_texture_data(scene, &img));
                    textures.extend(tex);
                    renderer.add_material(scene, tex, AlphaMode::Test, [1.0; 4], false)
                })
                .collect();
            let data = mesh_from_o3d(&m);
            let id = renderer.add_mesh(scene, &data);
            meshes.push(id);
            all_mats.extend(&mats);
            let inst = renderer.add_instance(scene, id, DVec3::ZERO, Mat4::IDENTITY, mats);
            let local = omsi_world::map_index::attachment_matrix(&omsi_scenery::sco::Attachment {
                ops: a.ops.clone(),
            });
            blocks.push((inst, local, n, data));

            let single_file = [
                dir.join(format!("ticket_{n}_single.o3d")),
                dir.join(format!("Ticket_{n}_single.o3d")),
            ]
            .into_iter()
            .find(|file| omsi_cfg::vfs::is_file(file));

            if let Some(file) = single_file {
                if let Ok(single) = omsi_o3d::load_mesh(&file).map_err(|e| log::warn!("{e}")) {
                    let mats: Vec<MaterialId> = single
                        .materials
                        .iter()
                        .map(|mat| {
                            let tex = omsi_texture::find_texture(&mat.texture, &dirs_ref)
                                .and_then(|p| world.textures.get_gpu_fast(&p))
                                .map(|(img, _)| renderer.add_texture_data(scene, &img));
                            textures.extend(tex);
                            renderer.add_material(scene, tex, AlphaMode::Test, [1.0; 4], false)
                        })
                        .collect();

                    let data = mesh_from_o3d(&single);
                    let mesh = renderer.add_mesh(scene, &data);
                    meshes.push(mesh);
                    all_mats.extend(&mats);
                    single_meshes.push((n, mesh, mats, data));
                    log::info!("Loaded individual ticket model: {}", file.display());
                }
            }
        }
        if !blocks.is_empty() {
            log::info!(
                "ticket blocks: {} of {} on the bus",
                blocks.len(),
                dir.display()
            );
        }
        log::info!(
            "Ticket blocks: {}, individual ticket models: {}",
            blocks.len(),
            single_meshes.len()
        );
        TicketBlocks {
            made_for: (bus.ty.def.path.clone(), pack.to_path_buf()),
            blocks,
            single_meshes,
            pending_tickets: Vec::new(),
            desk_tickets: Vec::new(),
            pending_ticket_removals: Vec::new(),
            meshes,
            mats: all_mats,
            textures,
        }
    }

    pub fn sync(&self, renderer: &Renderer, scene: &mut Scene, bus: &VehicleInstance) {
        let rot = bus.body_rotation();
        // (lit like the bus's own meshes: half the lamp, see `money::sync`)
        let interior = bus.interior_light() * 0.5;
        // Existing ticket blocks
        for (inst, local, _, _) in &self.blocks {
            renderer.set_transform(scene, *inst, bus.position, rot * *local);
            renderer.set_interior(scene, *inst, interior);
        }
        // Individual tickets on the desk
        for ticket in &self.desk_tickets {
            let on = ticket
                .parent
                .as_deref()
                .map(|n| mesh_of(bus, n))
                .unwrap_or(Mat4::IDENTITY);

            renderer.set_transform(
                scene,
                ticket.instance,
                bus.position,
                rot * on * ticket.local,
            );
            renderer.set_interior(scene, ticket.instance, interior);
        }
    }

    /// Take the blocks out of the picture for good: the bus they hung in is gone, or another
    /// set replaces them. Left in the scene they stood where that bus last was - in the air
    /// over the road, with no bus round them (#2340, #2399).
    pub fn remove(&self, renderer: &Renderer, scene: &mut Scene) {
        for (inst, ..) in &self.blocks {
            renderer.remove_instance(scene, *inst);
        }
        for ticket in &self.desk_tickets {
            renderer.remove_instance(scene, ticket.instance);
        }
        for m in &self.meshes {
            renderer.free_mesh(scene, *m);
        }
        for m in &self.mats {
            renderer.free_material(scene, *m);
        }
        for t in &self.textures {
            renderer.free_texture(scene, *t);
        }
    }

    /// Where each block is drawn (its ticket type and the middle of its mesh, from the bus's
    /// position in world axes): for tests that aim the mouse at them.
    pub fn centres(&self, bus: &VehicleInstance) -> Vec<(usize, Vec3)> {
        let rot = bus.body_rotation();
        self.blocks
            .iter()
            .filter(|b| !b.3.positions.is_empty())
            .map(|(_, local, n, data)| {
                let c = data.positions.iter().copied().sum::<Vec3>() / data.positions.len() as f32;
                (*n, (rot * *local).transform_point3(c))
            })
            .collect()
    }

    /// The ticket type of the block a ray from `origin` along `dir` hits first.
    pub fn hit(&self, origin: DVec3, dir: Vec3, bus: &VehicleInstance) -> Option<usize> {
        let o = (origin - bus.position).as_vec3();
        let rot = bus.body_rotation();
        self.blocks
            .iter()
            .filter_map(|(_, local, n, data)| {
                omsi_geometry::ray_mesh(o, dir, data, &(rot * *local)).map(|t| (t, *n))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|x| x.1)
    }

    /// Queue a ticket to be placed on the desk.
    pub fn request_ticket(&mut self, n: usize) {
        self.pending_tickets.push(n);
    }

    /// Take the next pending ticket request.
    pub fn take_ticket_request(&mut self) -> Option<usize> {
        if self.pending_tickets.is_empty() {
            return None;
        }

        Some(self.pending_tickets.remove(0))
    }

    /// Place an individual ticket on the desk.
    /// Existing tickets are kept.
    pub fn place_ticket(
        &mut self,
        n: usize,
        renderer: &Renderer,
        scene: &mut Scene,
        point: Vec3,
        var: [f32; 2],
        parent: Option<&str>,
        r: [f32; 3],
    ) -> bool {
        let Some((_, mesh, mats, _)) = self
            .single_meshes
            .iter()
            .find(|(ticket, _, _, _)| *ticket == n)
        else {
            log::warn!("No individual ticket model found for ticket type {n}");
            return false;
        };

        // Give each ticket a slightly different height to prevent z-fighting.
        let layer = self
            .desk_tickets
            .iter()
            .map(|ticket| ticket.layer)
            .max()
            .map_or(0, |max| max.saturating_add(1));
        let layered_point = point + Vec3::new(0.0, 0.0, layer as f32 * 0.001);
        let local = Money::coin_place(layered_point, var, r);
        let instance =
            renderer.add_instance(scene, *mesh, DVec3::ZERO, Mat4::IDENTITY, mats.clone());
        self.desk_tickets.push(DeskTicket {
            instance,
            ticket_type: n,
            local,
            parent: parent.map(str::to_owned),
            layer,
        });

        true
    }

    /// Remove one ticket of the requested type when the passenger takes it.
    pub fn take_ticket(
        &mut self,
        ticket_type: usize,
        renderer: &Renderer,
        scene: &mut Scene,
    ) -> bool {
        take_of_type(&mut self.desk_tickets, ticket_type)
            .map(|instance| renderer.remove_instance(scene, instance))
            .is_some()
    }

    /// The individual ticket hit by a ray from the mouse.
    pub fn hit_desk_ticket(
        &self,
        origin: DVec3,
        dir: Vec3,
        bus: &VehicleInstance,
    ) -> Option<usize> {
        let o = (origin - bus.position).as_vec3();
        let rot = bus.body_rotation();

        self.desk_tickets
            .iter()
            .filter_map(|ticket| {
                let data = self
                    .single_meshes
                    .iter()
                    .find(|(n, _, _, _)| *n == ticket.ticket_type)
                    .map(|(_, _, _, data)| data)?;
                let on = ticket
                    .parent
                    .as_deref()
                    .map(|n| mesh_of(bus, n))
                    .unwrap_or(Mat4::IDENTITY);
                let transform = rot * on * ticket.local;

                omsi_geometry::ray_mesh(o, dir, data, &transform)
                    .map(|distance| (distance, ticket.instance))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, instance)| instance)
    }

    pub fn request_remove_ticket(&mut self, instance: usize) {
        self.pending_ticket_removals.push(instance);
    }

    pub fn take_ticket_removal_request(&mut self) -> Option<usize> {
        if self.pending_ticket_removals.is_empty() {
            return None;
        }

        Some(self.pending_ticket_removals.remove(0))
    }

    pub fn remove_ticket_instance(
        &mut self,
        instance: usize,
        renderer: &Renderer,
        scene: &mut Scene,
    ) -> bool {
        take_instance(&mut self.desk_tickets, instance)
            .map(|instance| renderer.remove_instance(scene, instance))
            .is_some()
    }
}

fn take_of_type(desk: &mut Vec<DeskTicket>, ticket_type: usize) -> Option<usize> {
    let index = desk
        .iter()
        .position(|ticket| ticket.ticket_type == ticket_type)?;
    Some(desk.remove(index).instance)
}

fn take_instance(desk: &mut Vec<DeskTicket>, instance: usize) -> Option<usize> {
    let index = desk.iter().position(|ticket| ticket.instance == instance)?;
    Some(desk.remove(index).instance)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desk(tickets: &[(usize, usize)]) -> Vec<DeskTicket> {
        tickets
            .iter()
            .enumerate()
            .map(|(layer, &(instance, ticket_type))| DeskTicket {
                instance,
                ticket_type,
                local: Mat4::IDENTITY,
                parent: None,
                layer: layer as u32,
            })
            .collect()
    }

    fn left(desk: &[DeskTicket]) -> Vec<(usize, usize)> {
        desk.iter().map(|t| (t.instance, t.ticket_type)).collect()
    }

    #[test]
    fn the_card_is_a_card_with_its_chip_and_stripe_on_top() {
        let m = card_mesh();
        assert_eq!(m.ranges.len(), 3);
        assert_eq!(m.positions.len(), 3 * 24);
        let hi = m.positions.iter().copied().fold(Vec3::MIN, Vec3::max);
        let lo = m.positions.iter().copied().fold(Vec3::MAX, Vec3::min);
        assert!((hi.x - lo.x - CARD_SIZE.x).abs() < 1e-6 && lo.z == 0.0);
        for t in m.indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|k| m.positions[t[k] as usize]);
            let out = (b - a).cross(c - a);
            assert!(out.dot(m.normals[t[0] as usize]) > 0.0, "wound outwards");
        }
    }

    #[test]
    fn the_passenger_takes_the_accepted_type_and_leaves_a_later_one() {
        let mut d = desk(&[(10, 0), (11, 1)]);
        assert_eq!(take_of_type(&mut d, 0), Some(10));
        assert_eq!(left(&d), vec![(11, 1)]);
    }

    #[test]
    fn a_ticket_the_driver_took_back_is_not_taken_again_nor_swapped_for_another_type() {
        let mut d = desk(&[(10, 0), (11, 1)]);
        assert_eq!(take_instance(&mut d, 10), Some(10));
        assert_eq!(take_instance(&mut d, 10), None);
        assert_eq!(take_of_type(&mut d, 0), None);
        assert_eq!(left(&d), vec![(11, 1)]);

        let mut d = desk(&[(10, 0), (11, 1), (12, 0)]);
        assert_eq!(take_instance(&mut d, 10), Some(10));
        assert_eq!(take_of_type(&mut d, 0), Some(12));
        assert_eq!(left(&d), vec![(11, 1)]);
    }
}
