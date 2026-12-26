//! People's small things as drawn (`omsi_sim::human::carried::things`): a mesh a kind, a
//! material a colour, and an instance for everybody who has one out, kept for the next when
//! it is put away.

use glam::{DVec3, Mat4};
use omsi_render::{AlphaMode, MaterialId, MeshId, Renderer, Scene};
use omsi_sim::human::carried::things::{self, Held, THINGS, Thing};

/// Somebody's things: where the pose has them, and the instance of each (the drink, what is
/// read, the headphones).
#[derive(Default)]
pub struct Things {
    pub held: Held,
    drawn: [Option<(Thing, usize)>; 3],
}

impl Things {
    /// The instances drawn now and where each is in the body's frame.
    pub(crate) fn parts(&self) -> impl Iterator<Item = (usize, Mat4)> + '_ {
        let now = [self.held.drink, self.held.read, self.held.worn];
        let drawn = self.drawn.iter().zip(now);
        drawn.filter_map(|(drawn, now)| Some((drawn.as_ref()?.1, now?.1)))
    }
}

/// The meshes and materials, made when first needed, and the instances nobody uses now, by
/// kind.
#[derive(Default)]
pub struct Shelf {
    meshes: [Option<MeshId>; THINGS],
    colours: Vec<([f32; 3], MaterialId)>,
    spare: [Vec<usize>; THINGS],
}

impl Shelf {
    fn colour(&mut self, renderer: &Renderer, scene: &mut Scene, c: [f32; 3]) -> MaterialId {
        if let Some((_, m)) = self.colours.iter().find(|(k, _)| *k == c) {
            return *m;
        }
        let rgba = [c[0], c[1], c[2], 1.0];
        let m = renderer.add_material(scene, None, AlphaMode::Opaque, rgba, false);
        self.colours.push((c, m));
        m
    }

    fn take(&mut self, renderer: &Renderer, scene: &mut Scene, thing: Thing, id: u32) -> usize {
        let look = thing.looks()[thing.look(id)];
        let mats = look.map(|c| self.colour(renderer, scene, c));
        if let Some(i) = self.spare[thing as usize].pop() {
            for (slot, m) in mats.into_iter().enumerate() {
                renderer.set_material(scene, i, slot, m);
            }
            return i;
        }
        let mesh = *self.meshes[thing as usize]
            .get_or_insert_with(|| renderer.add_mesh(scene, &things::mesh(thing)));
        let mats = mats.to_vec();
        let i = renderer.add_instance(scene, mesh, DVec3::ZERO, Mat4::IDENTITY, mats);
        renderer.set_object_culling(scene, i, 0.17, 1.0, false);
        i
    }

    fn put_away(&mut self, drawn: &mut Option<(Thing, usize)>, hidden: &mut Vec<usize>) {
        if let Some((thing, i)) = drawn.take() {
            hidden.push(i);
            self.spare[thing as usize].push(i);
        }
    }

    /// Somebody has gone: theirs hidden (`hidden`) and kept for the next person.
    pub fn give_back(&mut self, t: &mut Things, hidden: &mut Vec<usize>) {
        for drawn in &mut t.drawn {
            self.put_away(drawn, hidden);
        }
        t.held = Held::default();
    }

    /// Draw person `id`'s things where the pose put them: the body drawn at a place, turned,
    /// and lit by the bus's lamps (`body`).
    pub fn place(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        id: u32,
        t: &mut Things,
        body: (DVec3, Mat4, f32),
        hidden: &mut Vec<usize>,
    ) {
        let (at, xf, interior) = body;
        let now = [t.held.drink, t.held.read, t.held.worn];
        for (now, drawn) in now.into_iter().zip(&mut t.drawn) {
            if drawn.map(|d| d.0) != now.map(|n| n.0) {
                self.put_away(drawn, hidden);
            }
            let Some((thing, local)) = now else { continue };
            let i = match *drawn {
                Some((_, i)) => i,
                None => {
                    let i = self.take(renderer, scene, thing, id);
                    hidden.retain(|h| *h != i);
                    renderer.set_params(scene, i, &[], true, &[]);
                    *drawn = Some((thing, i));
                    i
                }
            };
            renderer.set_transform(scene, i, at, xf * local);
            renderer.set_interior(scene, i, interior);
        }
    }
}
