//! What people carry and move with, as drawn (`omsi_sim::human::carried`). Each piece is one
//! of its models (the game's own and those of the props folder, already in the piece's
//! frame, see `carried::mesh::build`), else made from tubes, boxes and rings - one mesh per
//! variant for everybody, the variant chosen by the person's id, one instance per person
//! and one per wheel, kept for the next person with the same variant when somebody goes.

use glam::{Affine3A, Mat4, Vec3};
use hashbrown::HashMap;
use omsi_render::{AlphaMode, MaterialId, MeshId, Renderer, Scene};
use omsi_sim::human::carried::pack::Fits;
use omsi_sim::human::carried::things::Heads;
use omsi_sim::human::carried::{
    self, PIECES, Piece, mesh, mix, piece_on_floor, pieces, variant_index,
};
use omsi_sim::human::{HumanType, Pose, SLOTS, close_hand, fingers};
use omsi_sim::people::Carry;
use omsi_sim::view_events::PersonFrame;
use omsi_texture::gpu::TextureData;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use crate::people_phones::{Phone, Phones};
use crate::people_things::{Shelf, Things};
use crate::people_umbrellas::{Umbrella, Umbrellas};
pub use carried::{in_wheelchair, pose};
use carried::{phone, things};

/// The light copy of a piece is drawn from 6 m away at a field of view of 60 degrees: the
/// piece's size on the screen there (`set_lod_range`) for each metre of its radius.
const FAR_SIZE: f32 = 0.32;

/// A piece of somebody's: the instances of its body and of its wheels, each with its axle.
struct Drawn {
    body: usize,
    /// The light copy of the body that takes its place a few metres away.
    far: Option<usize>,
    /// A backpack's own straps, seen on the lap: worn, they are the figure's (`Kit::fits`).
    straps: Option<usize>,
    wheels: Vec<(Vec3, usize)>,
}

impl Drawn {
    fn all(&self) -> impl Iterator<Item = usize> + '_ {
        let wheels = self.wheels.iter().map(|w| w.1);
        self.bodies().chain(self.straps).chain(wheels)
    }

    fn bodies(&self) -> impl Iterator<Item = usize> + '_ {
        std::iter::once(self.body).chain(self.far)
    }
}

/// One of a piece's models: its body, its wheels, and its sets of materials (one a colour)
/// when it comes from a model file.
struct Variant {
    mesh: MeshId,
    far: Option<MeshId>,
    straps: Option<MeshId>,
    wheels: Vec<(Vec3, MeshId)>,
    sets: Option<Vec<Vec<MaterialId>>>,
    rare: bool,
}

/// One of a piece's models as read, with its materials' pictures.
struct Read {
    model: carried::model::Model,
    pictures: Vec<Option<TextureData>>,
}

/// Each piece's models, read on the background pool: on the frame, the first of each kind
/// was a hitch.
struct Reading {
    done: Receiver<(Piece, Vec<Read>)>,
    here: [Option<Vec<Read>>; PIECES],
}

impl Reading {
    fn start() -> Reading {
        let (send, done) = channel();
        crate::threads::background_pool().spawn(move || {
            for piece in Piece::ALL {
                if send.send((piece, read_models(piece))).is_err() {
                    return;
                }
            }
        });
        Reading {
            done,
            here: Default::default(),
        }
    }

    /// The models of `piece`: None while they are being read, none in it when they cannot be.
    fn take(&mut self, piece: Piece) -> Option<Vec<Read>> {
        loop {
            if let Some(models) = self.here[piece as usize].take() {
                return Some(models);
            }
            match self.done.try_recv() {
                Ok((piece, models)) => self.here[piece as usize] = Some(models),
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => return Some(Vec::new()),
            }
        }
    }
}

/// One person's pieces as drawn.
#[derive(Default)]
pub struct Worn {
    /// What the instances below were taken for.
    carry: Carry,
    /// The pieces' instances, with the variant each was taken for.
    inst: [Option<(Piece, usize, Drawn)>; 2],
    pub pose: carried::Pose,
    /// The straps over their shoulders while a backpack is worn: whose figure's they are, and
    /// the instance.
    fitted: Option<(usize, usize)>,
    /// Visibility as last given to the renderer, and that of a backpack's own straps.
    shown: [bool; 2],
    own_straps: Option<bool>,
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
            let straps = drawn.straps.filter(|_| self.own_straps == Some(true));
            let straps = straps.map(|i| (i, place));
            let bodies = drawn.bodies().map(move |i| (i, place));
            bodies.chain(straps).chain(turned)
        });
        let fitted = self.fitted.zip(self.pose.straps);
        let pieces = pieces.chain(fitted.map(|((_, i), at)| (i, at)));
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
        self.things.held.read = read.map(|r| (r.0, r.1));
        self.things.held.grips[1] = read.map(|r| r.2);
        self.phone.out = match read {
            Some(_) => None,
            None => phone::place(ty, body, bones),
        };
    }

    /// The fingers round what the hands hold, once the pose has everything where it is.
    pub fn close_hands(&self, p: &PersonFrame, ty: &HumanType, bones: &mut [Affine3A; SLOTS]) {
        fingers::open_hands(bones);
        for side in 0..2 {
            let small = match (side, &self.phone.out) {
                (1, Some(phone)) => Some(phone.grip),
                _ => self.things.held.grips[side],
            };
            let umbrella = self.umbrella.held.grip(p, side);
            if let Some((hold, on)) = umbrella.or(small).or(self.pose.grips[side]) {
                close_hand(&ty.rig, bones, side, &hold, on);
            }
        }
    }

    /// They have fallen from the pose `stood`: what they have with them goes along.
    pub fn fall(&mut self, p: &PersonFrame, stood: &[Affine3A; SLOTS], bones: &[Affine3A; SLOTS]) {
        self.pose.fall(p, stood, bones);
        self.umbrella.held.fall(p, stood, bones);
        self.things.held.fall(stood, bones);
        if let Some(phone) = &mut self.phone.out {
            phone.fall(stood, bones);
        }
    }
}

/// The pieces' meshes and materials, made when first needed, and the instances of people
/// gone, kept for the next.
pub struct Kit {
    /// Each piece's variants - the base model, then the drop-ins by name, or the one
    /// made-up shape where no model of it can be read. Made once, when the piece is
    /// first drawn, and shared by everybody with that variant.
    meshes: [Option<Vec<Variant>>; PIECES],
    /// (from the first piece asked for: the renderer has said by then what textures it takes)
    reading: Option<Reading>,
    /// The colours of bags and fabrics, then the dark trims, the metal and the tyres.
    colours: Vec<MaterialId>,
    trims: Vec<MaterialId>,
    /// Instances of people gone, by piece and variant: a spare is only handed to a
    /// person whose id picks that same variant.
    spare: [Vec<Vec<Drawn>>; PIECES],
    /// How a backpack sits on the figures, the straps' meshes and spare instances of them, and
    /// where the heads are (see `measure`).
    pub fits: Fits,
    straps: HashMap<usize, (MeshId, Vec<usize>)>,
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
            reading: None,
            colours: Vec::new(),
            trims: Vec::new(),
            spare: Default::default(),
            fits: Fits::default(),
            straps: HashMap::new(),
            heads: Heads::default(),
            umbrellas: Umbrellas::default(),
            phones: Phones::default(),
            shelf: Shelf::default(),
        }
    }
}

impl Kit {
    /// Measure the figure `ty` of person `p` where their things ask for it: once a figure.
    /// `head_done`: a head was measured in this frame, the next one waits for another.
    pub fn measure(&mut self, p: &PersonFrame, ty: &HumanType, head_done: &mut bool) {
        let key = ty as *const HumanType as usize;
        if carried::needs_back(p) {
            let fit = || carried::pack::fit(ty);
            self.fits.entry(key).or_insert_with(fit);
        }
        if things::needs_head(p)
            && !self.heads.contains_key(&key)
            && !std::mem::replace(head_done, true)
        {
            self.heads.insert(key, things::head_of(ty));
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
    /// somebody gone with that variant, else a new one. None while its models are being read.
    fn take(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        piece: Piece,
        id: u32,
    ) -> Option<(usize, Drawn)> {
        if self.meshes[piece as usize].is_none() {
            let reading = self.reading.get_or_insert_with(Reading::start);
            let mut models = make_models(renderer, scene, reading.take(piece)?);
            if models.is_empty() {
                models.push(Variant {
                    mesh: renderer.add_mesh(scene, &mesh::build(piece)),
                    far: None,
                    straps: None,
                    wheels: Vec::new(),
                    sets: None,
                    rare: false,
                });
            }
            self.meshes[piece as usize] = Some(models);
        }
        let variants = self.meshes[piece as usize].as_ref().unwrap();
        let variant = variant_index(
            id,
            piece,
            variants.len(),
            variants.last().is_some_and(|v| v.rare),
        );
        let spare = &mut self.spare[piece as usize];
        if spare.len() < variants.len() {
            spare.resize_with(variants.len(), Vec::new);
        }
        if let Some(drawn) = spare[variant].pop() {
            return Some((variant, drawn));
        }
        let Variant {
            mesh,
            far,
            straps,
            wheels,
            sets,
            ..
        } = &variants[variant];
        let (mesh, far, straps) = (*mesh, *far, *straps);
        let (wheels, own) = (wheels.clone(), sets.clone());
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
            far: far.map(&mut add),
            straps: straps.map(&mut add),
            wheels: wheels.into_iter().map(|(axle, m)| (axle, add(m))).collect(),
        };
        if let Some(far) = drawn.far {
            let size = radius * FAR_SIZE;
            renderer.set_lod_range(scene, drawn.body, size, f32::MAX);
            renderer.set_lod_range(scene, far, 0.0, size);
        }
        Some((variant, drawn))
    }

    /// Somebody has gone: their things hidden (`hidden`) and kept for the next person.
    pub fn give_back(&mut self, worn: &mut Worn, hidden: &mut Vec<usize>) {
        self.umbrellas.give_back(&mut worn.umbrella, hidden);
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
        self.loosen(worn, hidden);
        worn.carry = Carry::None;
        worn.shown = [false; 2];
    }

    fn loosen(&mut self, worn: &mut Worn, hidden: &mut Vec<usize>) {
        if let Some((figure, inst)) = worn.fitted.take() {
            hidden.push(inst);
            if let Some((_, spare)) = self.straps.get_mut(&figure) {
                spare.push(inst);
            }
        }
    }

    /// The straps of a worn backpack over the shoulders of the figure `ty`.
    fn strap(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        ty: &HumanType,
        worn: &mut Worn,
        (at, xf, interior): (glam::DVec3, Mat4, f32),
        hidden: &mut Vec<usize>,
    ) {
        let figure = ty as *const HumanType as usize;
        // (a model all in one piece has its own on it)
        let loose = worn.shown[0]
            && matches!(&worn.inst[0], Some((Piece::Backpack, _, d)) if d.straps.is_some());
        let place = worn.pose.straps.filter(|_| loose);
        if place.is_none() || worn.fitted.is_some_and(|f| f.0 != figure) {
            self.loosen(worn, hidden);
        }
        let (Some(place), Some(fit)) = (place, self.fits.get(&figure)) else {
            return;
        };
        if fit.straps.indices.is_empty() {
            return;
        }
        let inst = match worn.fitted {
            Some((_, inst)) => inst,
            None => {
                let made = || (renderer.add_mesh(scene, &fit.straps), Vec::new());
                let (mesh, spare) = self.straps.entry(figure).or_insert_with(made);
                let (mesh, spare) = (*mesh, spare.pop());
                let inst = spare.unwrap_or_else(|| {
                    let mats = vec![self.trims[0]];
                    let i =
                        renderer.add_instance(scene, mesh, glam::DVec3::ZERO, Mat4::IDENTITY, mats);
                    renderer.set_object_culling(scene, i, 0.4, 1.0, false);
                    // (4 mm off the clothes: the shadow is the body's)
                    renderer.set_casts_shadow(scene, i, false);
                    i
                });
                hidden.retain(|h| *h != inst);
                renderer.set_params(scene, inst, &[], true, &[]);
                worn.fitted = Some((figure, inst));
                inst
            }
        };
        renderer.set_transform(scene, inst, at, xf * place);
        renderer.set_interior(scene, inst, interior);
    }

    /// Draw person `p`'s pieces where the pose put them, the body drawn at `at` turned by
    /// `xf`.
    #[allow(clippy::too_many_arguments)]
    pub fn place(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        p: &PersonFrame,
        ty: &HumanType,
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
                let Some((variant, drawn)) = self.take(renderer, scene, piece, p.id) else {
                    continue;
                };
                hidden.retain(|h| drawn.all().all(|i| i != *h));
                worn.inst[k] = Some((piece, variant, drawn));
                worn.shown[k] = false;
                worn.own_straps = None;
            }
            let Some((_, _, drawn)) = &worn.inst[k] else {
                continue;
            };
            let own = show && worn.pose.straps.is_none();
            if show {
                let place = xf * worn.pose.local[k];
                // (hidden straps stay behind: moving everybody's costs as much as their bags)
                let bodies = drawn.bodies().chain(drawn.straps.filter(|_| own));
                let wheels = drawn.wheels.iter();
                let wheels = wheels.map(|(axle, i)| (*i, place * worn.pose.rolled.wheel(*axle)));
                for (inst, xf) in bodies.map(|i| (i, place)).chain(wheels) {
                    renderer.set_transform(scene, inst, at, xf);
                    renderer.set_interior(scene, inst, interior);
                }
            }
            if let Some(straps) = drawn.straps.filter(|_| worn.own_straps != Some(own)) {
                renderer.set_params(scene, straps, &[], own, &[]);
                worn.own_straps = Some(own);
            }
            if show != worn.shown[k] {
                for inst in drawn.all().filter(|i| Some(*i) != drawn.straps) {
                    renderer.set_params(scene, inst, &[], show, &[]);
                }
                worn.shown[k] = show;
            }
        }
        self.strap(renderer, scene, ty, worn, drawn, hidden);
    }
}

fn read_models(piece: Piece) -> Vec<Read> {
    let picture = |file: &Option<std::path::PathBuf>| {
        let read = omsi_texture::gpu::load_gpu(file.as_ref()?).ok();
        read.map(|(picture, _)| picture)
    };
    carried::model::load(piece)
        .into_iter()
        .map(|model| Read {
            pictures: model.materials.iter().map(|(f, _)| picture(f)).collect(),
            model,
        })
        .collect()
}

/// A piece's models - the base model and its variants, each with a set of materials for each
/// of its colours: none could be read, the piece is made.
fn make_models(renderer: &Renderer, scene: &mut Scene, read: Vec<Read>) -> Vec<Variant> {
    read.into_iter()
        .map(|Read { model: m, pictures }| {
            let texs: Vec<_> = pictures
                .iter()
                .map(|p| p.as_ref().map(|p| renderer.add_texture_data(scene, p)))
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
                far: m.far.as_ref().map(|f| renderer.add_mesh(scene, f)),
                straps: m.straps.as_ref().map(|s| renderer.add_mesh(scene, s)),
                wheels: m
                    .wheels
                    .iter()
                    .map(|(axle, w)| (*axle, renderer.add_mesh(scene, w)))
                    .collect(),
                sets: Some(sets),
                rare: m.rare,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_waits_for_its_models_and_is_made_up_when_they_do_not_come() {
        let (send, done) = channel();
        let mut reading = Reading {
            done,
            here: Default::default(),
        };
        assert!(reading.take(Piece::Pram).is_none(), "still being read");
        for piece in [Piece::Cane, Piece::Pram] {
            send.send((piece, read_models(piece))).unwrap();
        }
        assert_eq!(reading.take(Piece::Pram).unwrap().len(), 3);
        assert!(reading.take(Piece::Suitcase).is_none());
        drop(send);
        assert_eq!(reading.take(Piece::Cane).unwrap().len(), 3);
        assert!(reading.take(Piece::Suitcase).unwrap().is_empty());
    }

    #[test]
    fn everything_seen_goes_with_the_body_and_nothing_hidden() {
        let drawn = |body, wheels| Drawn {
            body,
            far: None,
            straps: None,
            wheels,
        };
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
            grip: Default::default(),
        });
        worn.shown = [false, true];
        assert_eq!(seen(&worn), [4, 5]);
        assert_eq!(worn.parts().next().unwrap().1, worn.pose.local[1]);
    }
}
