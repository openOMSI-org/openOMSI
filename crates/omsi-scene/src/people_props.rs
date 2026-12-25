//! What people carry and move with, as drawn (`omsi_sim::human::carried`). Each piece is one
//! of its models (the game's own and those of the props folder, already in the piece's
//! frame, see `carried::mesh::build`), else made from tubes, boxes and rings - one mesh per
//! variant for everybody, the variant chosen by the person's id, one instance per person
//! and one per wheel, kept for the next person with the same variant when somebody goes.

use glam::{Affine3A, Mat4, Vec3};
use omsi_render::{AlphaMode, MaterialId, MeshId, Renderer, Scene};
use omsi_sim::human::carried::things::Heads;
use omsi_sim::human::carried::{
    self, Backs, PIECES, Piece, mesh, mix, piece_on_floor, pieces, variant_index,
};
use omsi_sim::human::{HumanType, Pose, SLOTS};
use omsi_sim::people::Carry;
use omsi_sim::view_events::PersonFrame;

use crate::people_phones::{Phone, Phones};
use crate::people_things::{Shelf, Things};
use crate::people_umbrellas::{Umbrella, Umbrellas};
pub use carried::{in_wheelchair, pose};
use carried::{phone, things};

/// A piece of somebody's: the instances of its body and of its wheels, each with its axle.
struct Drawn {
    body: usize,
    wheels: Vec<(Vec3, usize)>,
}

impl Drawn {
    fn all(&self) -> impl Iterator<Item = usize> + '_ {
        std::iter::once(self.body).chain(self.wheels.iter().map(|w| w.1))
    }
}

/// One of a piece's models: its body, its wheels, and its sets of materials (one a colour)
/// when it comes from a model file.
struct Variant {
    mesh: MeshId,
    wheels: Vec<(Vec3, MeshId)>,
    sets: Option<Vec<Vec<MaterialId>>>,
}

/// One person's pieces as drawn.
#[derive(Default)]
pub struct Worn {
    /// What the instances below were taken for.
    carry: Carry,
    /// The pieces' instances, with the variant each was taken for.
    inst: [Option<(Piece, usize, Drawn)>; 2],
    pub pose: carried::Pose,
    /// Visibility as last given to the renderer.
    shown: [bool; 2],
    pub umbrella: Umbrella,
    pub phone: Phone,
    pub things: Things,
}

impl Worn {
    /// The hand that has an umbrella or a drink in it.
    pub fn in_hand(&self, p: &PersonFrame) -> Option<usize> {
        let umbrella = self.umbrella.held.in_hand(p);
        umbrella.or(self.things.held.in_hand())
    }

    /// What is drawn of all of it now: each instance and where it is in the body's frame.
    fn parts(&self) -> impl Iterator<Item = (usize, Mat4)> + '_ {
        let pieces = self.inst.iter().enumerate().filter(|(k, _)| self.shown[*k]);
        let pieces = pieces.filter_map(|(k, i)| Some((k, &i.as_ref()?.2)));
        let pieces = pieces.flat_map(move |(k, drawn)| {
            let place = self.pose.local[k];
            let wheels = drawn.wheels.iter();
            let turned = wheels.map(move |(axle, i)| (*i, place * self.pose.rolled.wheel(*axle)));
            std::iter::once((drawn.body, place)).chain(turned)
        });
        let small = self.phone.part().into_iter().chain(self.things.parts());
        pieces.chain(self.umbrella.parts()).chain(small)
    }

    /// The body is drawn at `at` turned by `xf` after all: what it has with it goes along.
    pub fn follow(&self, renderer: &Renderer, scene: &mut Scene, at: glam::DVec3, xf: Mat4) {
        for (inst, local) in self.parts() {
            renderer.set_transform(scene, inst, at, xf * local);
        }
    }

    /// The phone, the book or the newspaper that person `id` holds in the pose `body`.
    pub fn look_at(&mut self, id: u32, ty: &HumanType, body: &Pose, bones: &[Affine3A; SLOTS]) {
        let read = things::read(id, ty, body, bones);
        self.things.held.read = read;
        self.phone.out = match read {
            Some(_) => None,
            None => phone::place(ty, body, bones),
        };
    }
}

/// The pieces' meshes and materials, made when first needed, and the instances of people
/// gone, kept for the next.
pub struct Kit {
    /// Each piece's variants - the base model, then the drop-ins by name, or the one
    /// made-up shape where no model of it can be read. Loaded once, when the piece is
    /// first drawn, and shared by everybody with that variant.
    meshes: [Option<Vec<Variant>>; PIECES],
    /// The colours of bags and fabrics, then the dark trims, the metal and the tyres.
    colours: Vec<MaterialId>,
    trims: Vec<MaterialId>,
    /// Instances of people gone, by piece and variant: a spare is only handed to a
    /// person whose id picks that same variant.
    spare: [Vec<Vec<Drawn>>; PIECES],
    /// Where the backs of the figures are, and their heads (see `measure`).
    pub backs: Backs,
    pub heads: Heads,
    umbrellas: Umbrellas,
    phones: Phones,
    shelf: Shelf,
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
            heads: Heads::default(),
            umbrellas: Umbrellas::default(),
            phones: Phones::default(),
            shelf: Shelf::default(),
        }
    }
}

impl Kit {
    /// Measure the figure `ty` of person `p` where their things ask for it: once a figure.
    pub fn measure(&mut self, p: &PersonFrame, ty: &HumanType) {
        let key = ty as *const HumanType as usize;
        if carried::needs_back(p) {
            let back = || carried::back_of(ty);
            self.backs.entry(key).or_insert_with(back);
        }
        if things::needs_head(p) {
            let head = || things::head_of(ty);
            self.heads.entry(key).or_insert_with(head);
        }
    }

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
    ) -> (usize, Drawn) {
        if self.meshes[piece as usize].is_none() {
            let mut models = load_models(renderer, scene, piece);
            if models.is_empty() {
                models.push(Variant {
                    mesh: renderer.add_mesh(scene, &mesh::build(piece)),
                    wheels: Vec::new(),
                    sets: None,
                });
            }
            self.meshes[piece as usize] = Some(models);
        }
        let variants = self.meshes[piece as usize].as_ref().unwrap();
        let variant = variant_index(id, piece, variants.len());
        let spare = &mut self.spare[piece as usize];
        if spare.len() < variants.len() {
            spare.resize_with(variants.len(), Vec::new);
        }
        if let Some(drawn) = spare[variant].pop() {
            return (variant, drawn);
        }
        let Variant { mesh, wheels, sets } = &variants[variant];
        let (mesh, wheels, own) = (*mesh, wheels.clone(), sets.clone());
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
        // (the wheels are left out where the whole piece is, not before it)
        let radius = if piece_on_floor(piece) { 0.9 } else { 0.4 };
        let mut add = |mesh| {
            let mats = mats.clone();
            let i = renderer.add_instance(scene, mesh, glam::DVec3::ZERO, Mat4::IDENTITY, mats);
            renderer.set_object_culling(scene, i, radius, 1.0, false);
            i
        };
        let drawn = Drawn {
            body: add(mesh),
            wheels: wheels.into_iter().map(|(axle, m)| (axle, add(m))).collect(),
        };
        (variant, drawn)
    }

    /// Person `id` has gone: their things hidden (`hidden`) and kept for the next person.
    pub fn give_back(&mut self, id: u32, worn: &mut Worn, hidden: &mut Vec<usize>) {
        self.umbrellas.give_back(id, &mut worn.umbrella, hidden);
        self.phones.give_back(&mut worn.phone, hidden);
        self.shelf.give_back(&mut worn.things, hidden);
        self.put_down(worn, hidden);
    }

    fn put_down(&mut self, worn: &mut Worn, hidden: &mut Vec<usize>) {
        for (piece, variant, drawn) in worn.inst.iter_mut().filter_map(Option::take) {
            hidden.extend(drawn.all());
            let spare = &mut self.spare[piece as usize];
            if spare.len() <= variant {
                spare.resize_with(variant + 1, Vec::new);
            }
            spare[variant].push(drawn);
        }
        worn.carry = Carry::None;
        worn.shown = [false; 2];
    }

    /// Draw person `p`'s pieces where the pose put them, the body drawn at `at` turned by
    /// `xf`.
    #[allow(clippy::too_many_arguments)]
    pub fn place(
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
        let u = &mut worn.umbrella;
        self.umbrellas
            .place(renderer, scene, p, u, at, xf, interior, hidden);
        let drawn = (at, xf, interior);
        self.phones
            .place(renderer, scene, p.id, &mut worn.phone, drawn, hidden);
        self.shelf
            .place(renderer, scene, p.id, &mut worn.things, drawn, hidden);
        if worn.carry != p.carry {
            self.put_down(worn, hidden);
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
                let (variant, drawn) = self.take(renderer, scene, piece, p.id);
                hidden.retain(|h| drawn.all().all(|i| i != *h));
                worn.inst[k] = Some((piece, variant, drawn));
                worn.shown[k] = false;
            }
            let Some((_, _, drawn)) = &worn.inst[k] else {
                continue;
            };
            if show {
                let place = xf * worn.pose.local[k];
                renderer.set_transform(scene, drawn.body, at, place);
                for (axle, wheel) in &drawn.wheels {
                    let turned = worn.pose.rolled.wheel(*axle);
                    renderer.set_transform(scene, *wheel, at, place * turned);
                }
                for inst in drawn.all() {
                    renderer.set_interior(scene, inst, interior);
                }
            }
            if show != worn.shown[k] {
                for inst in drawn.all() {
                    renderer.set_params(scene, inst, &[], show, &[]);
                }
                worn.shown[k] = show;
            }
        }
    }
}

/// `piece`'s models - the base model and its variants, each with a set of materials for each
/// of its colours: none could be read, the piece is made.
fn load_models(renderer: &Renderer, scene: &mut Scene, piece: Piece) -> Vec<Variant> {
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
            Variant {
                mesh: renderer.add_mesh(scene, &m.mesh),
                wheels: m
                    .wheels
                    .iter()
                    .map(|(axle, w)| (*axle, renderer.add_mesh(scene, w)))
                    .collect(),
                sets: Some(sets),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_seen_goes_with_the_body_and_nothing_hidden() {
        let drawn = |body, wheels| Drawn { body, wheels };
        let mut worn = Worn {
            inst: [
                Some((
                    Piece::Suitcase,
                    0,
                    drawn(1, vec![(Vec3::X, 2), (Vec3::Y, 3)]),
                )),
                Some((Piece::Backpack, 0, drawn(4, Vec::new()))),
            ],
            shown: [true, false],
            ..Default::default()
        };
        worn.pose.local = [Mat4::from_translation(Vec3::Z); 2];
        worn.phone.drawn = Some((5, false));
        let seen = |w: &Worn| w.parts().map(|p| p.0).collect::<Vec<_>>();
        assert_eq!(seen(&worn), [1, 2, 3], "a phone put away is not drawn");
        worn.phone.out = Some(phone::Out {
            at: Mat4::IDENTITY,
            calls: false,
        });
        worn.shown = [false, true];
        assert_eq!(seen(&worn), [4, 5]);
        assert_eq!(worn.parts().next().unwrap().1, worn.pose.local[1]);
    }
}
