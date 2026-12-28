//! The people as the renderer sees them: their meshes and instances, the GPU side of the
//! human types, the posing and skinning, and the coins on the cash desk.
//!
//! The simulation does not touch the renderer. What it does that the renderer has to
//! follow - somebody appearing, somebody going, coins put on the desk - it writes down as
//! `BodyOp`s (`PeopleSim::bodies`), and the view replays them in the order they happened
//! ([`apply_people`]), right after the call that made them: the renderer sees the very
//! calls, in the very order, it saw when the simulation made them itself.
//!
//! The replay follows every `Humans` call that can make or remove people (`tick` - in
//! `steps::tick_humans` -, `populate`, `avatar`, `mirror_add`, `seed_riders`), with the
//! people's `PeopleView` (`SimView::people`, apart from the `Humans`); the coins handed out,
//! the ticket blocks and the posing are the view sync's (`view_sync::sync`).

use crate::humans::Humans;
use crate::scene::World;
use glam::{DVec3, Mat4, Vec3};
use hashbrown::HashMap;
use omsi_render::{AlphaMode, MaterialId, MeshId, Renderer, Scene};
use omsi_sim::VehicleInstance;
use omsi_sim::human::{BODY_SLOTS, HumanType, skin};
use omsi_sim::people::cabin::DrawnBus;
use omsi_sim::people::{BodyOp, BusId, Place};
use omsi_sim::view_events::{PeopleFrame, PersonFrame};
use std::path::PathBuf;
use std::sync::Arc;

mod animation;
mod avatars;
pub(crate) use avatars::{set_hour, speak};
use omsi_scene::people_props as belongings;
use omsi_sim::human::carried::things;

/// About how long one person's pose and skinning takes (s), and the work worth a helper
/// of the pool (see `omsi_cfg::par`).
const POSE_SECS: f64 = 25e-6;
const POSE_PER_HELPER: f64 = 0.5e-3;
/// How many people a frame are looked at for a roof over them, for their umbrellas.
const ROOFS_PER_FRAME: u32 = 4;

/// The renderer's side of the people, kept apart from the simulation (`view_sync::SimView`):
/// it starts afresh with every `Humans` (`PeopleView::new`, by `Humans::new`).
#[derive(Default)]
pub(crate) struct PeopleView {
    pub(crate) hidden: Vec<usize>,
    /// GPU side of the human types, shared by everyone of a type: textures by file and the
    /// materials of every (type, mesh) - each person used to upload its own copies - and
    /// the meshes and instances of the people who have gone, taken over by the next person
    /// of the same type (the skinned vertices are rewritten anyway). Without that every
    /// passenger who ever appeared kept a mesh, its textures and materials on the GPU.
    pub(crate) gpu_textures: HashMap<PathBuf, Option<omsi_render::TextureId>>,
    /// Per (type, clothing variant, mesh): its materials, and the meshes and instances of
    /// people who have gone, kept for the next person dressed alike.
    pub(crate) gpu_materials: HashMap<(usize, usize, usize), Vec<MaterialId>>,
    pub(crate) spare: HashMap<(usize, usize, usize), Vec<(MeshId, usize)>>,
    /// Everybody's meshes, instances and pose as drawn, by person id (the simulation's
    /// people hold none of it: `BodyOp::Spawn` makes the meshes here, `Retire` lets them go,
    /// `Renamed` follows a new id).
    pub(crate) people: HashMap<u32, PersonView>,
    /// What the posing reads of the simulation, taken at each sync (its buffer kept).
    pub(crate) frame: PeopleFrame,
    /// Reusable scratch for the poses of visible people. Avoid a fresh allocation every frame.
    pose_states: Vec<PersonView>,
    pub(crate) sync_frame: u32,
    /// Animation choice for this session, refreshed on Android in-process launches.
    pub(crate) enhanced_poses: bool,
    /// Whether people are skinned on the GPU this session (see `gpu_skinning_allowed`).
    /// The adapter is needed for the choice, so it is made at the first `pose`.
    pub(crate) gpu_skin: Option<bool>,
    pub(crate) mirror_hz: Option<f32>,
    /// The people are drawn with the avatars of "Character models: High quality" (this
    /// session's choice; see `avatars`).
    pub(crate) avatars: bool,
    /// The map's own figures, some of whom stay as they are among the avatars.
    own: Arc<omsi_sim::people::own_figures::OwnFigures>,
    /// Simulation time of the last `sync`.
    pub(crate) last_sync: f64,
    /// Last cleanup of ended voice envelopes (even when faces are offscreen).
    last_speech_cleanup: Option<std::time::Instant>,
    /// Frames synced, people posed and skinned, the time that took and the part of it spent
    /// uploading (ms), in total.
    pub(crate) pose_stats: (u32, usize, f64, f64),
    /// Who is posed this frame, per person (kept from frame to frame).
    due: Vec<bool>,
    /// The avatar textures whose PBR maps went up already.
    pbr_done: hashbrown::HashSet<PathBuf>,
    /// The avatars' pictures read ahead on the workers (see `avatars::Warm`).
    warm: avatars::Warm,
    /// `OMSI_TRACE_PAX=<csv>`: every person near the eye, every frame (see `sync`).
    pub(crate) trace: Option<std::io::BufWriter<std::fs::File>>,
    /// The tear-off ticket blocks of the player's bus (`money::TicketBlocks`).
    pub(crate) ticket_blocks: Option<crate::money::TicketBlocks>,
    /// What people carry and move with (see `belongings`).
    kit: belongings::Kit,
}

/// Local visual-only treatment for a compatible bus, separate from actual boarding.
/// A full bus ends the arm request but may keep the gaze for a short time.
fn apply_optional_bus_visual(
    p: &PersonFrame,
    st: &mut PersonView,
    ty: &HumanType,
    bones: &mut [glam::Affine3A; omsi_sim::human::SLOTS],
    enhanced: bool,
    camera: DVec3,
    dt: f32,
) {
    if p.hail_target.is_some() || st.hail_strength > 0.001 || st.full_look_strength > 0.001 {
        let eligible = enhanced
            && !p.puppet
            && p.hidden.is_none()
            && matches!(p.place, Place::Ground)
            && p.hail_target.is_some()
            && (p.position - camera).length_squared() < 300.0 * 300.0;
        let (signal_requested, full_requested) = omsi_sim::human::visual_hail_action(
            p.hail_signal_enabled,
            p.hail_reaction_enabled,
            p.hail_full,
        );
        // The arm stays up for a bus that has stopped at the stop; only the full-bus
        // acknowledgement is for one still approaching (#4356).
        let approaching = eligible && p.hail_moving;
        // Keep this gate across temporary target loss; only actual room
        // in the same bus permits a new full-bus acknowledgement.
        let allowed = p.hail_bus.is_some_and(|id| {
            st.full_gate
                .allow(id, p.hail_full, approaching && full_requested, dt)
        });
        let signalling = eligible && signal_requested;
        let reacting = approaching && full_requested && allowed;
        st.hail_strength +=
            ((signalling as u8 as f32) - st.hail_strength).clamp(-dt * 2.8, dt * 2.8);
        st.full_look_strength +=
            ((reacting as u8 as f32) - st.full_look_strength).clamp(-dt * 2.8, dt * 2.8);
        if !enhanced {
            st.hail_strength = 0.0;
            st.full_look_strength = 0.0;
        }
        let wave = st.hail_wrist.advance(st.hail_strength > 0.001, dt, p.id);
        let looking = st.hail_strength.max(st.full_look_strength);
        if looking > 0.001 && enhanced && !p.puppet {
            let target = p
                .hail_target
                .and_then(|bus| omsi_sim::human::hail_look_target(p.position, p.heading, bus));
            let torso = omsi_sim::human::slot_of(omsi_sim::human::BONE_MAIN).unwrap();
            let waiting_forward = bones[torso].transform_vector3(Vec3::Y);
            st.hail_look.advance(&ty.rig, bones, target, looking, dt);
            // (the arm with nothing in its hand, the right one first)
            let umbrella = st.worn.umbrella.held.raised(p);
            let other = umbrella.or(st.worn.things.held.in_hand());
            let (busy, _) = omsi_sim::human::carried::hands(p, other);
            if st.hail_strength > 0.001 && busy != [true; 2] {
                omsi_sim::human::accessory_hail_arm(
                    &ty.rig,
                    bones,
                    !busy[1] as usize,
                    waiting_forward,
                    st.hail_strength,
                    wave,
                );
            }
        }
    }
}

/// Update the face of a nearby human. Returns (near, active face pose, was active).
fn update_avatar_face(
    p: &PersonFrame,
    st: &mut PersonView,
    ty: &HumanType,
    camera: DVec3,
    dt: f32,
    hour: f32,
    frame_no: u32,
) -> (bool, bool, bool) {
    // an avatar's face near the eye: blinks, looks, expressions, the lips
    // (from the camera the picture is drawn from: a face is seen from there)
    let near = ty.face.is_some() && (p.position - camera).length() < avatars::FACE_DISTANCE;
    let mut face_now = false;
    if near {
        let face = st.face.get_or_insert_with(|| avatars::FaceView::new(p.id));
        let input = omsi_sim::human::face::FaceInput {
            paying: p.facts.activity == omsi_sim::human::Activity::Pay,
            walking: p.vel.length() > 0.3,
            talking: avatars::talking(p.id),
            hour,
            glare: 0.0,
            head_turn: (0.0, 0.0),
        };
        let mut w = *face.face.advance(&input, dt);
        {
            use omsi_sim::human::face::Channel as C;
            let force: &[C] = match omsi_cfg::flags::OMSI_DEBUG_FACE.var() {
                Some("smile") => &[C::SmileL, C::SmileR, C::CheekSquintL, C::CheekSquintR],
                Some("open") => &[C::JawOpen, C::VisemeAA],
                Some("blink") => &[C::BlinkL, C::BlinkR],
                _ => &[],
            };
            for c in force {
                w[*c as usize] = 1.0;
            }
        }
        if omsi_cfg::flags::OMSI_DEBUG_FACE.is_set() && (frame_no < 8 || frame_no % 30 == 0) {
            let mut top: Vec<(usize, f32)> = w
                .iter()
                .copied()
                .enumerate()
                .filter(|(_, v)| *v > 0.02)
                .collect();
            top.sort_by(|a, b| b.1.total_cmp(&a.1));
            log::info!(
                "face {} ({}): {:?} talking {:?}",
                p.id,
                ty.def
                    .path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy(),
                &top[..top.len().min(6)],
                input.talking
            );
        }
        face_now = ty.face_rest(0, &w, &mut face.rest);
        face.live = face_now;
    }
    let face_was = st.face.as_ref().is_some_and(|f| f.live);
    if !near {
        if let Some(f) = st.face.as_mut() {
            f.live = false;
        }
    }
    (near, face_now, face_was)
}

/// Diagnose visible T-poses only when the explicit diagnostic flag is enabled.
fn check_tpose(frame: &PeopleFrame, states: &[PersonView]) {
    // OMSI_CHECK_TPOSE=1: everybody drawn with the arms out (the file's rest pose): the
    // skinned mesh wider than 1.3 m from hand to hand
    if omsi_cfg::flags::OMSI_CHECK_TPOSE.is_set() {
        for (p, st) in frame.people.iter().zip(states) {
            let [who, pax] = p.debug.clone().unwrap_or_default();
            let Some((pos, _)) = st.skins.first() else {
                log::info!("t-pose? {who}: never skinned");
                continue;
            };
            let (lo, hi) = pos.iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| {
                (lo.min(v.x), hi.max(v.x))
            });
            if hi - lo > 1.3 {
                log::info!(
                    "t-pose: {who} width {:.2} skinned {} {pax}",
                    hi - lo,
                    st.skinned
                );
            }
        }
    }
}

impl PeopleView {
    pub(crate) fn new() -> PeopleView {
        PeopleView {
            hidden: Vec::new(),
            gpu_textures: HashMap::new(),
            gpu_materials: HashMap::new(),
            spare: HashMap::new(),
            people: HashMap::new(),
            frame: PeopleFrame::default(),
            pose_states: Vec::new(),
            sync_frame: 0,
            enhanced_poses: animation::enabled(),
            gpu_skin: None,
            mirror_hz: None,
            avatars: avatars::enabled(),
            own: Default::default(),
            last_sync: 0.0,
            last_speech_cleanup: None,
            pose_stats: (0, 0, 0.0, 0.0),
            due: Vec::new(),
            pbr_done: hashbrown::HashSet::new(),
            warm: avatars::Warm::default(),
            trace: omsi_cfg::flags::OMSI_TRACE_PAX
                .var()
                .and_then(|f| std::fs::File::create(f).ok())
                .map(|f| {
                    use std::io::Write;
                    let mut w = std::io::BufWriter::new(f);
                    let _ = writeln!(
                        w,
                        "t,id,state,ground,posed,x,y,z,heading,lx,ly,lz,rx,ry,rz,vx,vy"
                    );
                    w
                }),
            ticket_blocks: None,
            kit: belongings::Kit::default(),
        }
    }

    /// The renderer instances of the people, by person id in its order
    /// (`OMSI_SCENE_DIGEST`).
    pub(crate) fn instances(&self) -> Vec<(u64, usize)> {
        let mut ids: Vec<u32> = self.people.keys().copied().collect();
        ids.sort_unstable();
        ids.iter()
            .flat_map(|id| self.people[id].meshes.iter().map(|m| (*id as u64, m.1)))
            .collect()
    }

    /// `OMSI_TRACE_PAX` is writing a trace.
    pub(crate) fn tracing(&self) -> bool {
        self.trace.is_some()
    }
}

/// Bring the renderer up to what the people's calls did since the last time (see
/// [`BodyOp`]): called right after each call that can make or remove people, where those
/// calls used to show them themselves.
pub(crate) fn apply_people(
    h: &mut Humans,
    view: &mut PeopleView,
    world: &World,
    renderer: &Renderer,
    scene: &mut Scene,
) {
    h.show_bodies(view, world, renderer, scene);
}

impl Humans {
    /// Bring the renderer up to what the simulation did (see [`BodyOp`]).
    pub(crate) fn show_bodies(
        &mut self,
        view: &mut PeopleView,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
    ) {
        view.warm.drop_uploaded(&view.gpu_textures);
        view.warm.map_figures(&self.sim.types, &world.root);
        if !Arc::ptr_eq(&view.own, &self.sim.own_figures) {
            view.own = self.sim.own_figures.clone();
        }
        self.replay_bodies(view, Some(world), renderer, scene);
    }

    /// Bring the renderer up to the people who went since (the frame's `sync`; whatever
    /// made people or coins has shown them already).
    pub(super) fn catch_up_bodies(
        &mut self,
        view: &mut PeopleView,
        renderer: &Renderer,
        scene: &mut Scene,
    ) {
        self.replay_bodies(view, None, renderer, scene);
    }

    /// Replay the ops in order: up to the first that needs the world when there is none.
    fn replay_bodies(
        &mut self,
        view: &mut PeopleView,
        world: Option<&World>,
        renderer: &Renderer,
        scene: &mut Scene,
    ) {
        if self.sim.bodies.ops.is_empty() {
            return;
        }
        let ops = std::mem::take(&mut self.sim.bodies.ops);
        let mut ops = ops.into_iter();
        while let Some(op) = ops.next() {
            let world = match world {
                Some(w) => w,
                None if op.needs_world() => {
                    // (cannot happen: whatever makes such ops shows them right after it)
                    log::warn!("people: {} body changes left for later", ops.len() + 1);
                    self.sim.bodies.ops = std::iter::once(op).chain(ops).collect();
                    return;
                }
                None => {
                    match op {
                        BodyOp::Retire { id, tkey, variant } => {
                            view.retire_meshes(id, tkey, variant)
                        }
                        BodyOp::Renamed { from, to } => view.rename(from, to),
                        _ => unreachable!(),
                    }
                    continue;
                }
            };
            match op {
                BodyOp::Spawn {
                    id,
                    ty,
                    variant,
                    position,
                } => {
                    // (drawn as an avatar of the same kind when the player wants them)
                    let picked = if view.avatars {
                        avatars::pool().and_then(|p| p.pick(id, &ty, &view.own))
                    } else {
                        None
                    };
                    // an avatar nobody was drawn with yet: the content's own human until its
                    // pictures are read on a worker, then changed by `late_avatars`
                    let avatar = picked.clone().filter(|a| {
                        view.gpu_materials
                            .contains_key(&(Arc::as_ptr(a) as usize, 0, 0))
                    });
                    if let (Some(a), None) = (&picked, &avatar) {
                        view.warm.ready(a, &world.root, renderer.pbr_maps_enabled());
                    }
                    let t_make = std::time::Instant::now();
                    let meshes = match &avatar {
                        Some(a) => view.make_meshes(world, renderer, scene, a, 0, position),
                        None => view.make_meshes(world, renderer, scene, &ty, variant, position),
                    };
                    if omsi_cfg::flags::OMSI_PROFILE.is_set()
                        && t_make.elapsed().as_secs_f64() > 0.005
                    {
                        log::info!(
                            "people: {} drawn in {:.1} ms",
                            avatar
                                .as_ref()
                                .unwrap_or(&ty)
                                .def
                                .path
                                .file_stem()
                                .unwrap_or_default()
                                .to_string_lossy(),
                            t_make.elapsed().as_secs_f64() * 1000.0
                        );
                    }
                    let st = view.people.entry(id).or_default();
                    st.meshes = meshes;
                    st.skin_ready.clear();
                    st.gpu_pose = false;
                    st.seat_known = false;
                    st.seat_want = 0.0;
                    // (somebody who came before the avatars were loaded gets one later, see `pose`)
                    st.avatar_checked = (!view.avatars || avatars::pool().is_some())
                        && picked.is_none() == avatar.is_none();
                    st.made_as = (Arc::as_ptr(&ty) as usize, variant);
                    st.avatar = avatar;
                }
                BodyOp::Retire { id, tkey, variant } => view.retire_meshes(id, tkey, variant),
                BodyOp::Renamed { from, to } => view.rename(from, to),
                BodyOp::Coins {
                    coins,
                    point,
                    var,
                    change,
                    parent,
                } => {
                    if let Some(m) = self.sim.money.as_mut() {
                        crate::money::place(
                            m,
                            world,
                            renderer,
                            scene,
                            &coins,
                            point,
                            var,
                            change,
                            parent.as_deref(),
                        );
                    }
                }
            }
        }
    }
}

impl PeopleView {
    /// Person `id` has gone: their meshes hidden and kept for the next person of the type
    /// (`tkey`) dressed alike (`variant`).
    fn retire_meshes(&mut self, id: u32, tkey: usize, variant: usize) {
        let mut person = self.people.remove(&id);
        if let Some(p) = person.as_mut() {
            self.kit.give_back(&mut p.worn, &mut self.hidden);
        }
        // (an avatar's meshes go to the next person drawn with the same avatar)
        let (tkey, variant) = match person.as_ref().and_then(|p| p.avatar.as_ref()) {
            Some(a) => (Arc::as_ptr(a) as usize, 0),
            None => (tkey, variant),
        };
        let meshes = person.map(|p| p.meshes).unwrap_or_default();
        for (mi, m) in meshes.iter().enumerate() {
            self.hidden.push(m.1);
            self.spare.entry((tkey, variant, mi)).or_default().push(*m);
        }
    }

    /// Person `from` is called `to` from now on.
    fn rename(&mut self, from: u32, to: u32) {
        if let Some(m) = self.people.remove(&from) {
            self.people.insert(to, m);
        }
    }

    /// The meshes and instances of somebody new: those of somebody gone dressed alike, else
    /// made afresh (with the type's materials, made once per type and clothes).
    fn make_meshes(
        &mut self,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
        ty: &Arc<HumanType>,
        variant: usize,
        position: DVec3,
    ) -> Vec<(MeshId, usize)> {
        let tkey = Arc::as_ptr(ty) as usize;
        let mut meshes = Vec::new();
        for (mi, hm) in ty.meshes.iter().enumerate() {
            let key = (tkey, variant, mi);
            // somebody of this type has gone: their mesh and instance
            if let Some((id, inst)) = self.spare.get_mut(&key).and_then(|v| v.pop()) {
                self.hidden.retain(|h| *h != inst);
                renderer.set_transform(scene, inst, position, Mat4::IDENTITY);
                renderer.set_params(scene, inst, &[], true, &[]);
                meshes.push((id, inst));
                continue;
            }
            if !self.gpu_materials.contains_key(&key) {
                let dirs = ty.texture_dirs(&world.root);
                let mut mats = Vec::new();
                for (k, m) in hm.materials.iter().enumerate() {
                    // the variant's texture from its own folder first, else the default
                    let found = avatars::material_texture(ty, &dirs, &m.texture, variant);
                    if found.is_none() && !m.texture.trim().is_empty() {
                        log::warn!(
                            "human {}: texture {} not found",
                            ty.def.path.display(),
                            m.texture
                        );
                    }
                    let found_path = found.clone();
                    // (read ahead on a worker for an avatar, see `avatars::Warm`)
                    let mut pre = found.as_ref().and_then(|p| self.warm.prepared.remove(p));
                    let tex = match found {
                        Some(path) => match self.gpu_textures.get(&path) {
                            Some(t) => *t,
                            None => {
                                let data = match pre
                                    .as_mut()
                                    .and_then(|p| p.0.take())
                                    .or_else(|| crate::driver::character::picture(&path))
                                {
                                    Some(d) => Some(d),
                                    None => world.textures.get_gpu_fast(&path).map(|(img, _)| img),
                                };
                                let t = data.map(|img| renderer.add_texture_data(scene, &img));
                                world.textures.release(&path);
                                self.gpu_textures.insert(path, t);
                                t
                            }
                        },
                        None => None,
                    };
                    let alpha = match hm.alpha.get(k).copied().unwrap_or(0) {
                        1 => AlphaMode::Test,
                        2 => AlphaMode::Blend,
                        _ => AlphaMode::Opaque,
                    };
                    // an avatar's normal maps lie beside its colour textures (`<texture>_normal`)
                    let pbr_on = ty.face.is_some() && renderer.pbr_maps_enabled();
                    if let (Some(t), Some(path), true) = (tex, found_path.as_ref(), pbr_on) {
                        if self.pbr_done.insert(path.clone()) {
                            let set = match pre {
                                Some((_, set)) => set,
                                None => omsi_texture::pbr::load_set(&omsi_texture::pbr::find(path)),
                            };
                            if let Some(set) = set {
                                renderer.add_pbr_maps(scene, t, &set);
                            }
                        }
                    }
                    // (a body: its cut-out hair and clothes are not leaves, see `MaterialExtra::solid`)
                    let extra = omsi_render::MaterialExtra {
                        solid: true,
                        ..Default::default()
                    };
                    mats.push(renderer.add_material_extra(
                        scene, tex, alpha, [1.0; 4], false, None, None, None, None, [0.0; 3], extra,
                    ));
                }
                self.gpu_materials.insert(key, mats);
            }
            let mats = self.gpu_materials[&key].clone();
            let id = renderer.add_mesh(scene, &hm.data);
            let inst = renderer.add_instance(scene, id, position, Mat4::IDENTITY, mats);
            meshes.push((id, inst));
        }
        let radius = person_radius(ty);
        for &(_, inst) in &meshes {
            renderer.set_object_culling(
                scene,
                inst,
                radius,
                ty.model.detail_factor,
                ty.model.no_distance_check,
            );
        }
        meshes
    }
}

/// The ticket blocks taken out of the picture (the player's bus they hung in is gone or
/// another bus is driven): left in the scene they hung in the air where it last stood.
pub(crate) fn drop_ticket_blocks(view: &mut PeopleView, renderer: &Renderer, scene: &mut Scene) {
    if let Some(b) = view.ticket_blocks.take() {
        b.remove(renderer, scene);
    }
}

impl Humans {
    /// Coins the driver handed out (from the host's GiveChangeCoin list) onto the change point.
    pub fn give_change(
        &mut self,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
        coins: &[usize],
    ) {
        if coins.is_empty() {
            return;
        }
        let point = self.sim.player_cabin.as_ref().and_then(|c| {
            c.data
                .change_points
                .first()
                .or(c.data.money_points.first())
                .cloned()
        });
        if let (Some(m), Some(pt)) = (self.sim.money.as_mut(), point) {
            crate::money::place(
                m,
                world,
                renderer,
                scene,
                coins,
                Vec3::from(pt.pos),
                pt.var,
                true,
                pt.parent.as_deref(),
            );
        }
    }

    pub(crate) fn sync_money(
        &mut self,
        view: &mut PeopleView,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
        bus: &VehicleInstance,
    ) {
        if let Some(m) = self.sim.money.as_mut() {
            crate::money::sync(m, renderer, scene, bus);
        }
        if let Some(pack) = self.sim.tickets.as_ref().map(|t| &t.path) {
            // (compared in place: both paths were copied for it every frame)
            let fresh = view
                .ticket_blocks
                .as_ref()
                .is_none_or(|b| b.made_for.0 != bus.ty.def.path || b.made_for.1 != *pack);
            if fresh {
                // (the blocks of the bus driven before go: they stayed in the air where it was)
                drop_ticket_blocks(view, renderer, scene);
                if !bus.ty.def.attachments.is_empty() {
                    view.ticket_blocks = Some(crate::money::TicketBlocks::new(
                        world, renderer, scene, bus, pack,
                    ));
                }
            }
        } else {
            drop_ticket_blocks(view, renderer, scene);
        }

        // The same sale-money point used by passenger payments.
        let sale_point = self
            .sim
            .player_cabin
            .as_ref()
            .and_then(|c| c.money_var.clone());
        if let Some(b) = view.ticket_blocks.as_mut() {
            if let Some((point, var, parent)) = sale_point.as_ref() {
                while let Some(n) = b.take_ticket_request() {
                    // Use the same random placement algorithm as coins.
                    let r = self
                        .sim
                        .money
                        .as_mut()
                        .map(|m| [m.rand_f(), m.rand_f(), m.rand_f()])
                        .unwrap_or([0.5, 0.5, 0.0]);

                    b.place_ticket(n, renderer, scene, *point, *var, parent.as_deref(), r);
                }
            }
            while let Some(instance) = b.take_ticket_removal_request() {
                b.remove_ticket_instance(instance, renderer, scene);
            }
            b.sync(renderer, scene, bus);
        }
    }

    /// Skin the people due for a new pose and push transforms to the renderer: the people
    /// who went since first, then what the posing reads of them is taken into the view's
    /// `PeopleFrame` and posed from it ([`PeopleView::pose`]).
    pub(super) fn sync(
        &mut self,
        view: &mut PeopleView,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
        camera: DVec3,
    ) {
        let now = std::time::Instant::now();
        if view
            .last_speech_cleanup
            .is_none_or(|last| now.duration_since(last) >= std::time::Duration::from_secs(10))
        {
            avatars::trim_finished_speech();
            view.last_speech_cleanup = Some(now);
        }
        self.catch_up_bodies(view, renderer, scene);
        self.sim.snapshot_into(&mut view.frame);
        view.pose(world, renderer, scene, camera);
    }
}

impl PeopleView {
    pub(crate) fn follow_buses<'a>(
        &self,
        vehicle_of: impl Fn(BusId) -> Option<&'a VehicleInstance>,
        avatar: Option<u32>,
        renderer: &Renderer,
        scene: &mut Scene,
    ) -> Option<DVec3> {
        let mut drawn: HashMap<BusId, Option<(usize, DrawnBus)>> = HashMap::new();
        let mut moved = None;
        for p in &self.frame.people {
            let Place::Bus(b, l) = p.place else { continue };
            let found = drawn.entry(b).or_insert_with(|| {
                let k = self.frame.buses.iter().position(|x| x.id == b)?;
                vehicle_of(b).map(|v| (k, DrawnBus::of(v, &self.frame.buses[k].cabin)))
            });
            let Some((k, d)) = found.as_ref() else {
                continue;
            };
            // (where they are drawn: with what is left of a glide onto their seat, see
            // `animation::bones`)
            let st = self.people.get(&p.id);
            let (glide, glide_world) = st.map(|s| (s.glide, s.glide_world)).unwrap_or_default();
            let (at, heading, tilt) = self.frame.buses[*k].follow(
                d,
                l + glide,
                p.position + glide_world,
                p.heading,
                p.tilt,
            );
            if avatar == Some(p.id) {
                moved = Some(at - p.position - glide_world);
            }
            let Some(st) = st else { continue };
            let xf = tilt * Mat4::from_rotation_z((-heading).to_radians() as f32);
            let at = at + st.on_seat(p, xf);
            for (_, inst) in &st.meshes {
                renderer.set_transform(scene, *inst, at, xf);
            }
            st.worn.follow(renderer, scene, at, xf);
        }
        moved
    }
}

/// One person as the renderer has them: their meshes and instances, and their pose as
/// drawn (none of it is the simulation's).
#[derive(Default)]
pub(crate) struct PersonView {
    pub(crate) meshes: Vec<(MeshId, usize)>,
    clip_t: f32,
    /// Skinned positions and normals, per mesh.
    skins: Vec<(Vec<Vec3>, Vec<Vec3>)>,
    /// The bones the skins were made with, and whether this frame's pose changed them
    /// (somebody standing still keeps the mesh of the frame before: skinning and uploading
    /// thirty waiting people every frame took 2 ms of the frame at a bus station).
    skin_bones: Option<[glam::Affine3A; omsi_sim::human::SLOTS]>,
    pose_changed: bool,
    /// This pose is skinned on the GPU (`Renderer::pose_skinned_mesh`), not in `skins`.
    gpu_pose: bool,
    /// Per mesh: its rest vertices and weights are on the GPU (see `set_mesh_skin`).
    skin_ready: Vec<bool>,
    /// How far a seated person is moved forward off the seat back (m, eased).
    seat_shift: f32,
    /// How far the pose asks the person to be moved (m): worked out when the pose changes.
    seat_want: f32,
    /// Whether `seat_want` has been worked out for this seat (a seated body is skinned on
    /// the CPU once; afterwards the GPU's pose keeps the shift).
    seat_known: bool,
    /// Whether this person has ever been posed (an unposed model is the file's T-pose).
    skinned: bool,
    /// Frames since the last pose and where the person stood then (the
    /// feet of a mesh posed a frame ago stay on the floor when it is drawn there).
    since_posed: u32,
    since_posed_secs: f32,
    posed_at: (DVec3, f64),
    /// The interior light as drawn: it follows the bus's over a moment (stepping through
    /// the door, people lit up and went dark again from one frame to the next).
    lit: f32,
    /// Ankles of the last pose (model frame), for `OMSI_TRACE_PAX`.
    pub(super) ankles: [Vec3; 2],
    /// The earlier IK/foot-planted animation, allocated only for the enhanced poses.
    pub(super) procedural: Option<omsi_sim::human::Pose>,
    /// Local-only cosmetic gesture; never changes bus stops or tasks.
    hail_strength: f32,
    /// Full-bus acknowledgement independent of the raised-arm hailing.
    full_look_strength: f32,
    full_gate: omsi_sim::human::FullBusHail<BusId>,
    hail_wrist: omsi_sim::human::HailWrist,
    hail_look: omsi_sim::human::HailLook,
    /// A jump of the person's place within a bus (onto the seat, as Omsi.exe puts them
    /// there) drawn as a glide instead: what is left of it in the bus's frame, the same in
    /// the world for the drawing, and the place last frame (the bus, where).
    pub(super) glide: glam::Vec3,
    pub(super) glide_world: DVec3,
    pub(super) last_place: Option<(u64, DVec3)>,
    pub(super) last_world: DVec3,
    /// The avatar this person is drawn with ("Character models: High quality"), else the
    /// content's own type.
    pub(crate) avatar: Option<Arc<HumanType>>,
    /// The avatar's face (made when it is first near the eye).
    face: Option<avatars::FaceView>,
    /// Whether the avatar was chosen (the avatars were loaded when the person came).
    avatar_checked: bool,
    /// The content type and clothing the meshes were made for (type key, variant).
    made_as: (usize, usize),
    /// What they carry, as drawn.
    worn: belongings::Worn,
}

impl PersonView {
    /// How far from their place on the seat person `p` is drawn, turned by `xf`: an avatar
    /// at its own seat height in place of the content type's (the simulation put the feet
    /// that far under the seat point), and `seat_shift` forward.
    fn on_seat(&self, p: &PersonFrame, xf: Mat4) -> DVec3 {
        let mut by = xf
            .transform_vector3(Vec3::Y * self.seat_shift.max(0.0))
            .as_dvec3();
        if let (Some(a), omsi_sim::human::Activity::Sit) = (&self.avatar, p.facts.activity) {
            by.z += (p.ty.def.seat_height - a.def.seat_height).clamp(-0.25, 0.25) as f64;
        }
        by
    }
}

/// How far behind a seated person's anchor (the hip) the back may reach: what the seats of
/// the stock buses leave a person of OMSI's own (the deepest of them sits 0.17 m behind
/// it); the avatars' robes and hair are held to less.
const CONTENT_SEAT_DEPTH: f32 = 0.18;
const AVATAR_SEAT_DEPTH: f32 = 0.13;

/// How far a seated body must move forward (m, at most 0.12) so that nothing between the
/// hip and 0.7 m above it reaches further back than `depth`.
fn seat_back_shift(skinned: &[Vec3], hip_z: f32, depth: f32) -> f32 {
    let rear = skinned
        .iter()
        .filter(|v| v.z > hip_z - 0.05 && v.z < hip_z + 0.70)
        .map(|v| v.y)
        .fold(f32::MAX, f32::min);
    if rear == f32::MAX {
        return 0.0;
    }
    (-depth - rear).clamp(0.0, 0.12)
}

/// Forget a seat's forward target once the person is no longer sitting. The target belongs
/// to the seat, not to the skinning backend: a passenger who stands up and is posed on the
/// GPU straight away must not keep the displacement of the seat they left.
fn clear_seat_target(st: &mut PersonView, activity: omsi_sim::human::Activity) {
    if !matches!(activity, omsi_sim::human::Activity::Sit) {
        st.seat_want = 0.0;
        st.seat_known = false;
    }
}

/// Whether people are skinned on the GPU this session: only where it pays - poses that
/// change often (the enhanced animation: 81.7 against 59.3 FPS on a P102-100) on a discrete
/// card. The original animation costs 0.33 ms a frame and integrated graphics showed no
/// gain, so both stay on the CPU, as do faces and a seated body's first pose (see `pose`).
/// `OMSI_SKIN_GPU` forces the compute path, `OMSI_SKIN_CPU` the CPU one.
fn gpu_skinning_allowed(
    device_type: wgpu::DeviceType,
    enhanced_poses: bool,
    force_cpu: bool,
    force_gpu: bool,
) -> bool {
    if force_cpu {
        return false;
    }
    if force_gpu {
        return true;
    }
    enhanced_poses && device_type == wgpu::DeviceType::DiscreteGpu
}

impl PeopleView {
    /// The people who came before the avatars were loaded: drawn as theirs now (their
    /// meshes given back as those of somebody gone).
    fn late_avatars(&mut self, world: &World, renderer: &Renderer, scene: &mut Scene) {
        if !self.avatars || self.people.values().all(|p| p.avatar_checked) {
            return;
        }
        let Some(pool) = avatars::pool() else { return };
        let waiting: Vec<(u32, Arc<HumanType>, DVec3)> = self
            .frame
            .people
            .iter()
            .filter(|p| self.people.get(&p.id).is_some_and(|st| !st.avatar_checked))
            .map(|p| (p.id, p.ty.clone(), p.position))
            .collect();
        // (one avatar's pictures up per frame: each is several large textures)
        let mut first_uploads = 0;
        for (id, ty, position) in waiting {
            if self.people.get(&id).is_none_or(|st| st.avatar_checked) {
                continue;
            }
            let a = pool.pick(id, &ty, &self.own);
            if let Some(a) = &a {
                if !self
                    .gpu_materials
                    .contains_key(&(Arc::as_ptr(a) as usize, 0, 0))
                {
                    if !self.warm.ready(a, &world.root, renderer.pbr_maps_enabled())
                        || first_uploads > 0
                    {
                        continue;
                    }
                    first_uploads += 1;
                }
            }
            let Some(st) = self.people.get_mut(&id) else {
                continue;
            };
            st.avatar_checked = true;
            let Some(a) = a else { continue };
            let old = std::mem::take(&mut st.meshes);
            let (tkey, variant) = st.made_as;
            for (mi, m) in old.iter().enumerate() {
                renderer.set_params(scene, m.1, &[], false, &[]);
                self.spare.entry((tkey, variant, mi)).or_default().push(*m);
            }
            let meshes = self.make_meshes(world, renderer, scene, &a, 0, position);
            let Some(st) = self.people.get_mut(&id) else {
                continue;
            };
            st.meshes = meshes;
            st.avatar = Some(a);
            st.skins.clear();
            st.skin_ready.clear();
            st.skin_bones = None;
            st.skinned = false;
            st.gpu_pose = false;
            st.seat_known = false;
            st.seat_want = 0.0;
        }
    }

    /// Pose and skin the people of `self.frame` that are due, and push their transforms to
    /// the renderer. Near people are posed every frame, far ones every few frames and people
    /// out of view rarely; the posing and skinning run in parallel. Reads nothing of the
    /// simulation but the frame.
    pub(crate) fn pose(
        &mut self,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
        camera: DVec3,
    ) {
        for inst in self.hidden.drain(..) {
            renderer.set_params(scene, inst, &[], false, &[]);
        }
        let started = std::time::Instant::now();
        self.sync_frame = self.sync_frame.wrapping_add(1);
        self.late_avatars(world, renderer, scene);
        let frame = std::mem::take(&mut self.frame);
        let eye = frame.eye;
        let from = eye.map(|e| e.pos).unwrap_or(camera);
        // synced only now and then (offscreen snapshots): everybody is posed afresh
        let all = frame.time - self.last_sync > 0.12;
        let sdt = (frame.time - self.last_sync).clamp(0.0, 0.5) as f32;
        self.last_sync = frame.time;
        // everybody's pose as drawn, in the frame's order (put back below)
        let mut states = std::mem::take(&mut self.pose_states);
        states.clear();
        states.extend(
            frame
                .people
                .iter()
                .map(|p| self.people.remove(&p.id).unwrap_or_default()),
        );
        let mut due = std::mem::take(&mut self.due);
        due.clear();
        let mirror_every = match self.mirror_hz {
            None => 1,
            Some(hz) if hz > 0.0 => ((1.0 / hz) / sdt.max(1e-3) + 0.05).floor().max(1.0) as u32,
            Some(_) => 2,
        };
        for (k, (p, st)) in frame.people.iter().zip(states.iter_mut()).enumerate() {
            st.since_posed = st.since_posed.saturating_add(1);
            st.since_posed_secs += sdt;
            let d = p.position + DVec3::Z * 0.9 - from;
            let dist = d.length();
            let visible = match eye {
                Some(e) => dist < 4.0 || d.dot(e.fwd) / dist.max(1e-3) > e.cos_half - 0.15,
                None => true,
            };
            // everybody the eye can make out is posed every frame: a pose every other
            // frame at 12-30 m moved walkers in steps and made planted feet shiver
            let every = if dist < 30.0 && visible {
                1
            } else if dist < 30.0 {
                mirror_every
            } else if !visible {
                12
            } else if dist < 45.0 {
                1
            } else if dist < 90.0 {
                2
            } else if dist < 160.0 {
                3
            } else {
                6
            };
            let every = if p.vel.length_squared() < 1e-4 && dist > 20.0 {
                every * 2
            } else {
                every
            };
            // spread the far ones over the frames
            let turn = (self.sync_frame + k as u32) % every == 0;
            due.push(
                !st.skinned
                    || all
                    || (st.since_posed >= every && (turn || st.since_posed >= 2 * every)),
            );
        }
        let n_due = due.iter().filter(|d| **d).count();
        let enhanced = self.enhanced_poses;
        let gpu_skin = match self.gpu_skin {
            Some(allowed) => allowed,
            None => {
                // (the adapter is cloned for its type only: once a session)
                let device_type = renderer
                    .adapter()
                    .map_or(wgpu::DeviceType::Other, |a| a.get_info().device_type);
                let allowed = gpu_skinning_allowed(
                    device_type,
                    enhanced,
                    omsi_cfg::flags::OMSI_SKIN_CPU.is_set(),
                    omsi_cfg::flags::OMSI_SKIN_GPU.is_set(),
                );
                self.gpu_skin = Some(allowed);
                allowed
            }
        };
        let buses: HashMap<_, _> = if enhanced {
            frame.buses.iter().map(|b| (b.id, b)).collect()
        } else {
            HashMap::new()
        };
        let t_measure = std::time::Instant::now();
        for ((p, st), _) in frame
            .people
            .iter()
            .zip(states.iter())
            .zip(&due)
            .filter(|(_, go)| **go)
        {
            self.kit.measure(p, st.avatar.as_ref().unwrap_or(&p.ty));
        }
        let ms = t_measure.elapsed().as_secs_f64() * 1e3;
        if ms > 20.0 {
            log::info!("people: figures measured for what they carry in {ms:.1} ms");
        }
        let (fits, heads) = (&self.kit.fits, &self.kit.heads);
        let carries = frame.umbrellas.is_some();
        let hour = avatars::hour();
        let frame_no = self.sync_frame;
        let pose_one = |(p, st): &mut (&PersonFrame, &mut PersonView)| {
            // the type drawn: the person's avatar, else the content's own
            let ty = st.avatar.clone().unwrap_or_else(|| p.ty.clone());
            let dt = st.since_posed_secs.max(sdt).min(0.25);
            // Preserve the OMSI-original pose unless the enhanced A/B mode is requested. (A
            // player's figure kneels and jumps, which OMSI's people cannot.)
            let mut bones = if enhanced || p.puppet {
                animation::bones(p, &ty, st, dt, world, &buses, &frame.buses)
            } else {
                let mut bones = omsi_sim::human::slots_from_omsi(&p.anim.bones(&ty.omsi));
                animation::keep_seated_arms_inside(p, &ty, st.glide, &frame.buses, &mut bones);
                bones
            };
            apply_optional_bus_visual(p, st, &ty, &mut bones, enhanced, camera, dt);
            belongings::pose(p, &ty, &mut bones, &mut st.worn.pose, fits, dt);
            st.worn.umbrella.pose(p, &ty, &mut bones, dt);
            let held = &mut st.worn.things.held;
            things::pose(p, &ty, &mut bones, held, heads, carries, dt);
            if let Some(fall) = &p.facts.fall {
                let stood = bones;
                omsi_sim::human::tumble(&ty.rig, &mut bones, fall);
                st.worn.fall(p, &stood, &bones);
            }
            // (last: a fall moves the hands, not the fingers)
            st.worn.close_hands(p, &ty, &mut bones);
            let (near, face_now, face_was) =
                update_avatar_face(p, st, &ty, camera, dt, hour, frame_no);
            let PersonView {
                skins,
                skin_bones,
                pose_changed,
                face,
                gpu_pose,
                seat_known,
                ..
            } = &mut **st;
            *pose_changed = false;
            if bones.iter().any(|b| !b.is_finite()) && (!skins.is_empty() || *gpu_pose) {
                // keep the last good mesh (the rest pose would be the file's T-pose)
                return;
            }
            // (the same bones as the mesh was made with: nothing to skin or upload - unless
            // the face moves, or has just gone back to rest)
            if !face_now
                && !(face_was && !near)
                && (*gpu_pose || skins.len() == ty.meshes.len())
                && skin_bones
                    .as_ref()
                    .is_some_and(|b| b.iter().zip(&bones).all(|(a, c)| a.abs_diff_eq(*c, 1e-6)))
            {
                return;
            }
            // Everybody but a face close to the eye is skinned on the GPU, a seated body
            // too: its first pose is made here on the CPU once, to work out how far forward
            // it sits, and later poses (a passenger who leans or looks around) are the GPU's.
            // Where the GPU pays for itself this session is `gpu_skin`; faces and the first
            // pose of a seated body always stay on the CPU.
            let sitting = matches!(p.facts.activity, omsi_sim::human::Activity::Sit);
            let gpu = gpu_skin && !face_now && (!sitting || *seat_known);
            *gpu_pose = gpu;
            if gpu {
                *skin_bones = Some(bones);
                *pose_changed = true;
                return;
            }
            skins.resize_with(ty.meshes.len(), Default::default);
            for (k, m) in ty.meshes.iter().enumerate() {
                let (pos, nrm) = &mut skins[k];
                match face.as_ref().filter(|_| face_now && k == 0) {
                    Some(f) => omsi_sim::human::skin_from(m, &f.rest, &bones, pos, nrm),
                    None => skin(m, &bones, pos, nrm),
                }
            }
            *skin_bones = Some(bones);
            *pose_changed = true;
        };
        let mut looks = ROOFS_PER_FRAME;
        for (p, st) in frame.people.iter().zip(states.iter_mut()) {
            let (rain, stand) = (frame.umbrellas, &frame.buses);
            let umbrella = &mut st.worn.umbrella;
            umbrella.look(world, rain, stand, p, sdt, &mut looks);
        }
        // Posed on this thread, with workers of the pool joining in only when there is work
        // for them (`frame_each`): handed to the pool whole (a par_iter from this thread) the
        // frame waited for its busy workers - Spandau, 9 people a frame: 2.4 ms against ~0.2
        // ms posed here, and up to 39 ms in the frames where the workers were busy.
        let mut due_people: Vec<(&PersonFrame, &mut PersonView)> = frame
            .people
            .iter()
            .zip(states.iter_mut())
            .zip(&due)
            .filter(|(_, go)| **go)
            .map(|(pair, _)| pair)
            .collect();
        let helpers =
            omsi_cfg::par::helpers_for(due_people.len() as f64 * POSE_SECS, POSE_PER_HELPER);
        omsi_cfg::par::frame_each(&mut due_people, helpers, |pair| pose_one(pair));
        drop(due_people);
        let upload_ms =
            self.upload_and_place(renderer, scene, &frame, &mut states, &due, sdt, from);
        check_tpose(&frame, &states);
        drop(buses);
        for (p, st) in frame.people.iter().zip(states.drain(..)) {
            self.people.insert(p.id, st);
        }
        self.pose_states = states;
        self.frame = frame;
        self.due = due;
        self.pose_stats.0 += 1;
        self.pose_stats.1 += n_due;
        self.pose_stats.2 += started.elapsed().as_secs_f64() * 1000.0;
        self.pose_stats.3 += upload_ms;
    }

    /// Upload each person's pose, place the person and push the transforms to the renderer.
    /// Returns the milliseconds the upload took, for `pose_stats`.
    fn upload_and_place(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        frame: &PeopleFrame,
        states: &mut [PersonView],
        due: &[bool],
        sdt: f32,
        from: DVec3,
    ) -> f64 {
        let upload = std::time::Instant::now();
        for ((p, st), &go) in frame.people.iter().zip(states.iter_mut()).zip(due) {
            // (a seat's forward target leaves with the seat, whichever backend poses the
            // person: a previously seated passenger must not keep the old displacement)
            clear_seat_target(st, p.facts.activity);
            if go {
                if st.pose_changed || !st.skinned {
                    let ty = st.avatar.as_ref().unwrap_or(&p.ty);
                    // (the scan of the skin's vertices is for a new pose only, and a seated
                    // body is skinned here the first time for it)
                    if !st.gpu_pose && matches!(p.facts.activity, omsi_sim::human::Activity::Sit) {
                        if let Some((pos, _)) = st.skins.first() {
                            st.seat_known = true;
                            st.seat_want = seat_back_shift(
                                pos,
                                ty.rig.hip[1].z,
                                if st.avatar.is_some() {
                                    AVATAR_SEAT_DEPTH
                                } else {
                                    CONTENT_SEAT_DEPTH
                                },
                            );
                        }
                    }
                    if st.gpu_pose {
                        let bones = st.skin_bones.expect("a GPU pose keeps its bones");
                        let mut ok = true;
                        st.skin_ready.resize(st.meshes.len(), false);
                        for (k, (id, _)) in st.meshes.iter().enumerate() {
                            let Some(m) = ty.meshes.get(k) else {
                                continue;
                            };
                            if !st.skin_ready[k] {
                                let skin: Vec<omsi_render::SkinVertex> = m
                                    .skin
                                    .iter()
                                    .map(|i| omsi_render::SkinVertex {
                                        bones: i.slot,
                                        weights: i.weight,
                                    })
                                    .collect();
                                st.skin_ready[k] =
                                    renderer.set_mesh_skin(scene, *id, &m.data, &skin);
                            }
                            ok &= st.skin_ready[k]
                                && renderer.pose_skinned_mesh(scene, *id, &bones, BODY_SLOTS);
                            if !ok {
                                break;
                            }
                        }
                        if !ok {
                            // a device or mesh the GPU cannot skin: skin it here as before
                            st.gpu_pose = false;
                            st.skins.resize_with(ty.meshes.len(), Default::default);
                            for (k, (id, _)) in st.meshes.iter().enumerate() {
                                let Some(m) = ty.meshes.get(k) else {
                                    continue;
                                };
                                let (pos, nrm) = &mut st.skins[k];
                                skin(m, &bones, pos, nrm);
                                renderer.update_mesh(scene, *id, pos, nrm, &m.data.uvs);
                            }
                        }
                    } else {
                        for (k, (id, _)) in st.meshes.iter().enumerate() {
                            if let (Some((pos, nrm)), Some(m)) = (st.skins.get(k), ty.meshes.get(k))
                            {
                                renderer.update_mesh(scene, *id, pos, nrm, &m.data.uvs);
                            }
                        }
                    }
                }
                st.skinned = true;
                st.since_posed = 0;
                st.since_posed_secs = 0.0;
                st.posed_at = (p.position + st.glide_world, p.heading);
            }
            // riders go with their bus; on the ground a mesh not posed this frame goes on
            // with the body too (left where it was posed, a far walker moved in jerks -
            // its feet slide a few centimetres instead, which nobody sees at that distance)
            let (mut at, heading) = match p.place {
                Place::Ground if go => st.posed_at,
                _ => (p.position + st.glide_world, p.heading),
            };
            // a seated person's back stays clear of the seat back: whoever sits deeper
            // than the seats were made for (a long robe, hair, a leaning trunk) is
            // moved forward on the seat, eased
            let want = st.seat_want;
            st.seat_shift += (want - st.seat_shift).clamp(-0.4 * sdt, 0.4 * sdt);
            // (riders with the tilt of their floor)
            let tilt = if matches!(p.place, Place::Bus(..)) {
                p.tilt
            } else {
                Mat4::IDENTITY
            };
            let xf = tilt * Mat4::from_rotation_z((-heading).to_radians() as f32);
            at += st.on_seat(p, xf);
            let lit_to = if matches!(p.place, Place::Bus(..)) {
                p.interior
            } else {
                0.0
            };
            st.lit += (lit_to - st.lit) * (sdt / 0.4).min(1.0);
            for (_, inst) in &st.meshes {
                renderer.set_transform(scene, *inst, at, xf);
                renderer.set_interior(scene, *inst, st.lit * 0.5);
            }
            self.kit.place(
                renderer,
                scene,
                p,
                st.avatar.as_ref().unwrap_or(&p.ty),
                &mut st.worn,
                at,
                xf,
                st.lit * 0.5,
                &mut self.hidden,
            );
            if p.hidden.is_some()
                && omsi_cfg::flags::OMSI_DEBUG_FOOT.is_set()
                && self.sync_frame % 30 == 0
            {
                log::info!(
                    "avatar drawn at ({:.2}, {:.2}, {:.2}) heading {:.0} place {:?} go {}",
                    at.x,
                    at.y,
                    at.z,
                    heading,
                    matches!(p.place, Place::Ground),
                    go
                );
            }
            if let Some(hide) = p.hidden {
                // (the first-person view: the avatar's own body out of the picture; set
                // every frame, the posing would show it again)
                for (_, inst) in &st.meshes {
                    renderer.set_params(scene, *inst, &[], !hide, &[]);
                }
            }
            if let Some(t) = self.trace.as_mut() {
                // OMSI_TRACE_PAX: where the mesh is drawn and where its ankles are, per frame
                if (at - from).length() < 40.0 {
                    use std::io::Write;
                    let a = |k: usize| at + (xf.transform_vector3(st.ankles[k])).as_dvec3();
                    let (l, r) = (a(0), a(1));
                    let _ = writeln!(
                        t,
                        "{:.4},{},{},{},{},{:.4},{:.4},{:.4},{:.2},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.3},{:.3}",
                        frame.time,
                        p.id,
                        p.state,
                        matches!(p.place, Place::Ground) as u8,
                        go as u8,
                        at.x,
                        at.y,
                        at.z,
                        heading,
                        l.x,
                        l.y,
                        l.z,
                        r.x,
                        r.y,
                        r.z,
                        p.vel.x,
                        p.vel.y
                    );
                }
            }
        }
        upload.elapsed().as_secs_f64() * 1000.0
    }
}

#[cfg(test)]
mod seat_back_tests {
    use super::*;

    #[test]
    fn only_a_back_deeper_than_the_seat_allows_is_moved_forward() {
        let hip = 0.9;
        let body = |rear: f32| {
            vec![
                Vec3::new(0.0, rear, hip + 0.2),
                Vec3::new(0.0, 0.1, hip + 0.2),
                Vec3::new(0.0, -2.0, 0.1),
            ]
        };
        // (the point far behind lies below the window: a foot, not a back)
        assert_eq!(seat_back_shift(&body(-0.10), hip, 0.15), 0.0);
        assert!((seat_back_shift(&body(-0.22), hip, 0.15) - 0.07).abs() < 1e-6);
        assert_eq!(seat_back_shift(&body(-1.0), hip, 0.15), 0.12);
        assert_eq!(seat_back_shift(&[], hip, 0.15), 0.0);
    }

    #[test]
    fn leaving_the_seat_clears_its_forward_target_on_the_gpu_path() {
        let mut st = PersonView {
            seat_want: 0.12,
            seat_known: true,
            gpu_pose: true,
            ..Default::default()
        };
        clear_seat_target(&mut st, omsi_sim::human::Activity::Sit);
        assert_eq!(st.seat_want, 0.12);
        assert!(st.seat_known);
        // (standing up: the GPU pose must not keep the seat's displacement)
        clear_seat_target(&mut st, omsi_sim::human::Activity::Walk);
        assert_eq!(st.seat_want, 0.0);
        assert!(!st.seat_known);
    }
}

#[cfg(test)]
mod gpu_skin_tests {
    use super::*;
    use wgpu::DeviceType;

    #[test]
    fn the_gpu_path_is_chosen_only_where_it_pays() {
        // (the measured win: the enhanced animation on a discrete card)
        assert!(gpu_skinning_allowed(
            DeviceType::DiscreteGpu,
            true,
            false,
            false
        ));
        // (the original animation keeps seated bodies still: posing costs 0.33 ms a frame)
        assert!(!gpu_skinning_allowed(
            DeviceType::DiscreteGpu,
            false,
            false,
            false
        ));
        // (integrated graphics showed no gain)
        for chip in [
            DeviceType::IntegratedGpu,
            DeviceType::VirtualGpu,
            DeviceType::Cpu,
            DeviceType::Other,
        ] {
            assert!(
                !gpu_skinning_allowed(chip, true, false, false),
                "{chip:?} must keep the CPU path"
            );
        }
    }

    #[test]
    fn the_flags_force_either_path() {
        // (an A/B on an integrated chip or with the original animation)
        assert!(gpu_skinning_allowed(
            DeviceType::IntegratedGpu,
            false,
            false,
            true
        ));
        assert!(!gpu_skinning_allowed(
            DeviceType::DiscreteGpu,
            true,
            true,
            false
        ));
        // (the CPU flag wins when both are set)
        assert!(!gpu_skinning_allowed(
            DeviceType::DiscreteGpu,
            true,
            true,
            true
        ));
    }
}

fn person_radius(ty: &HumanType) -> f32 {
    ty.meshes
        .iter()
        .flat_map(|m| &m.data.positions)
        .map(|p| p.length())
        .fold(0.0f32, f32::max)
}
