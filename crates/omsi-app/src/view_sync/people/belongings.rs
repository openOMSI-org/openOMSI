//! What people carry and move with, as drawn (`omsi_sim::human::carried`). Each piece is a
//! model of the props folder (`<piece>.glb` and its drop-in variants
//! `<piece>__<variant>.glb`, already in the piece's frame, see `carried::mesh::build`),
//! else made from tubes, boxes and rings - one mesh per variant for everybody, the
//! variant chosen by the person's id, one instance per person, kept for the next person
//! with the same variant when somebody goes.

use glam::Mat4;
use omsi_render::{AlphaMode, MaterialId, MeshId, Renderer, Scene};
use omsi_sim::human::carried::{
    self, Backs, PIECES, Piece, mesh, mix, piece_on_floor, pieces, variant_index,
};
use omsi_sim::people::Carry;
use omsi_sim::view_events::PersonFrame;

pub(super) use carried::{back_of, in_wheelchair, needs_back, pose};

/// One person's pieces as drawn.
#[derive(Default)]
pub(crate) struct Worn {
    /// What the instances below were taken for.
    carry: Carry,
    /// The pieces' instances, with the variant each was taken for.
    inst: [Option<(Piece, usize, usize)>; 2],
    pub(super) pose: carried::Pose,
    /// Visibility as last given to the renderer.
    shown: [bool; 2],
}

/// The pieces' meshes and materials, made when first needed, and the instances of people
/// gone, kept for the next.
pub(crate) struct Kit {
    /// Each piece's variants - the base model, then the drop-ins by name, or the one
    /// made-up shape where the props folder has none - each with its own sets of
    /// materials (one a colour) when it comes from a model file. Loaded once, when the
    /// piece is first drawn, and shared by everybody with that variant.
    meshes: [Option<Vec<(MeshId, Option<Vec<Vec<MaterialId>>>)>>; PIECES],
    /// The colours of bags and fabrics, then the dark trims, the metal and the tyres.
    colours: Vec<MaterialId>,
    trims: Vec<MaterialId>,
    /// Instances of people gone, by piece and variant: a spare is only handed to a
    /// person whose id picks that same variant.
    spare: [Vec<Vec<usize>>; PIECES],
    /// Where the backs of the figures are (see `back_of`).
    pub(super) backs: Backs,
}

impl Default for Kit {
    fn default() -> Kit {
        // the props folder is scanned once, here at the start, so the drop-in
        // variants in it are in their pieces' rotation from the first person drawn
        carried::model::discover();
        Kit {
            meshes: Default::default(),
            colours: Vec::new(),
            trims: Vec::new(),
            spare: Default::default(),
            backs: Backs::default(),
        }
    }
}

impl Kit {
    fn materials(&mut self, renderer: &Renderer, scene: &mut Scene) {
        if !self.colours.is_empty() {
            return;
        }
        let plain = |c: [f32; 3]| [c[0], c[1], c[2], 1.0];
        for c in mesh::COLOURS {
            self.colours.push(renderer.add_material(
                scene,
                None,
                AlphaMode::Opaque,
                plain(c),
                false,
            ));
        }
        for c in mesh::TRIMS {
            self.trims
                .push(renderer.add_material(scene, None, AlphaMode::Opaque, plain(c), false));
        }
    }

    /// An instance of `piece` for person `id`, of the variant their id picks: one of
    /// somebody gone with that variant, else a new one.
    fn take(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        piece: Piece,
        id: u32,
    ) -> (usize, usize) {
        if self.meshes[piece as usize].is_none() {
            let models = load_models(renderer, scene, piece);
            self.meshes[piece as usize] = Some(if models.is_empty() {
                vec![(renderer.add_mesh(scene, &mesh::build(piece)), None)]
            } else {
                models
                    .into_iter()
                    .map(|(m, sets)| (m, Some(sets)))
                    .collect()
            });
        }
        let variants = self.meshes[piece as usize].as_ref().unwrap();
        let variant = variant_index(id, piece, variants.len());
        let spare = &mut self.spare[piece as usize];
        if spare.len() < variants.len() {
            spare.resize_with(variants.len(), Vec::new);
        }
        if let Some(inst) = spare[variant].pop() {
            return (variant, inst);
        }
        let (mesh, own) = variants[variant].clone();
        self.materials(renderer, scene);
        let pick = |n: usize| (mix(id, piece as u64 + 11) % n as u64) as usize;
        let mats = own
            .map(|sets| sets[pick(sets.len())].clone())
            .unwrap_or_else(|| {
                let colour = self.colours[pick(mesh::COLOURS.len())];
                std::iter::once(colour)
                    .chain(self.trims.iter().copied())
                    .collect()
            });
        let inst = renderer.add_instance(scene, mesh, glam::DVec3::ZERO, Mat4::IDENTITY, mats);
        let radius = if piece_on_floor(piece) { 0.9 } else { 0.4 };
        renderer.set_object_culling(scene, inst, radius, 1.0, false);
        (variant, inst)
    }

    /// Somebody has gone: their pieces hidden (`hidden`) and kept for the next person.
    pub(super) fn give_back(&mut self, worn: &mut Worn, hidden: &mut Vec<usize>) {
        for (piece, variant, inst) in worn.inst.iter_mut().filter_map(Option::take) {
            hidden.push(inst);
            let spare = &mut self.spare[piece as usize];
            if spare.len() <= variant {
                spare.resize_with(variant + 1, Vec::new);
            }
            spare[variant].push(inst);
        }
        worn.carry = Carry::None;
        worn.shown = [false; 2];
    }

    /// Draw person `p`'s pieces where the pose put them, the body drawn at `at` turned by
    /// `xf`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn place(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        p: &PersonFrame,
        worn: &mut Worn,
        at: glam::DVec3,
        xf: Mat4,
        interior: f32,
        hidden: &mut Vec<usize>,
    ) {
        if worn.carry != p.carry {
            self.give_back(worn, hidden);
            worn.carry = p.carry;
        }
        if p.carry == Carry::None {
            return;
        }
        let list = pieces(p.carry, p.id);
        let away = p.hidden == Some(true);
        for k in 0..2 {
            let Some((piece, _)) = list[k] else { continue };
            let show = worn.pose.show[k] && !away;
            if worn.inst[k].is_none() {
                if !show {
                    continue;
                }
                let (variant, inst) = self.take(renderer, scene, piece, p.id);
                hidden.retain(|h| *h != inst);
                worn.inst[k] = Some((piece, variant, inst));
                worn.shown[k] = false;
            }
            let Some((_, _, inst)) = worn.inst[k] else {
                continue;
            };
            if show {
                renderer.set_transform(scene, inst, at, xf * worn.pose.local[k]);
                renderer.set_interior(scene, inst, interior);
            }
            if show != worn.shown[k] {
                renderer.set_params(scene, inst, &[], show, &[]);
                worn.shown[k] = show;
            }
        }
    }
}

/// `piece`'s models from the props folder - the base model and its drop-in variants,
/// each with a set of materials for each of its colours: none there, the piece is made.
fn load_models(
    renderer: &Renderer,
    scene: &mut Scene,
    piece: Piece,
) -> Vec<(MeshId, Vec<Vec<MaterialId>>)> {
    carried::model::load(piece)
        .into_iter()
        .map(|m| {
            let texs: Vec<_> = m
                .materials
                .iter()
                .map(|(t, _)| {
                    let img = t.as_ref().and_then(|t| omsi_texture::gpu::load_gpu(t).ok());
                    img.map(|(img, _)| renderer.add_texture_data(scene, &img))
                })
                .collect();
            let base: Vec<MaterialId> = m
                .materials
                .iter()
                .zip(&texs)
                .map(|((_, d), t)| renderer.add_material(scene, *t, AlphaMode::Opaque, *d, false))
                .collect();
            let mut sets: Vec<Vec<MaterialId>> = m
                .colours
                .iter()
                .map(|c| {
                    let mut set = base.clone();
                    for &k in m.tint.iter().filter(|&&k| k < base.len()) {
                        set[k] = renderer.add_material(
                            scene,
                            texs[k],
                            AlphaMode::Opaque,
                            [c[0], c[1], c[2], 1.0],
                            false,
                        );
                    }
                    set
                })
                .collect();
            if sets.is_empty() {
                sets.push(base);
            }
            (renderer.add_mesh(scene, &m.mesh), sets)
        })
        .collect()
}
