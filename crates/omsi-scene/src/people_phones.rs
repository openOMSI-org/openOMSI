//! People's phones as drawn (`omsi_sim::human::carried::phone`): one mesh and an instance
//! for everybody who has one out, kept for the next when it is put away.

use glam::{DVec3, Mat4};
use omsi_render::{AlphaMode, MaterialId, MeshId, Renderer, Scene};
use omsi_sim::human::carried::phone;

/// The case and the screen (linear colours).
const LOOKS: [[f32; 4]; 2] = [[0.015, 0.015, 0.018, 1.0], [0.28, 0.36, 0.48, 1.0]];

/// Somebody's phone: where the pose has it in the body's frame, and its instance.
#[derive(Default)]
pub struct Phone {
    pub at: Option<Mat4>,
    drawn: Option<usize>,
}

/// The mesh, made when first needed, and the instances nobody uses now.
#[derive(Default)]
pub struct Phones {
    made: Option<(MeshId, Vec<MaterialId>)>,
    spare: Vec<usize>,
}

impl Phones {
    fn take(&mut self, renderer: &Renderer, scene: &mut Scene) -> usize {
        if let Some(i) = self.spare.pop() {
            return i;
        }
        let (mesh, mats) = self.made.get_or_insert_with(|| {
            let mats = LOOKS
                .map(|c| renderer.add_material(scene, None, AlphaMode::Opaque, c, false))
                .to_vec();
            (renderer.add_mesh(scene, &phone::mesh()), mats)
        });
        let i = renderer.add_instance(scene, *mesh, DVec3::ZERO, Mat4::IDENTITY, mats.clone());
        renderer.set_object_culling(scene, i, 0.09, 1.0, false);
        i
    }

    /// Put away: hidden (`hidden`) and kept for the next person.
    pub fn give_back(&mut self, p: &mut Phone, hidden: &mut Vec<usize>) {
        if let Some(i) = p.drawn.take() {
            hidden.push(i);
            self.spare.push(i);
        }
    }

    /// Draw a phone where the pose put it: the body drawn at a place, turned, and lit by the
    /// bus's lamps (`body`).
    pub fn place(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        p: &mut Phone,
        (at, xf, interior): (DVec3, Mat4, f32),
        hidden: &mut Vec<usize>,
    ) {
        let Some(local) = p.at else {
            self.give_back(p, hidden);
            return;
        };
        let i = match p.drawn {
            Some(i) => i,
            None => {
                let i = self.take(renderer, scene);
                hidden.retain(|h| *h != i);
                renderer.set_params(scene, i, &[], true, &[]);
                *p.drawn.insert(i)
            }
        };
        renderer.set_transform(scene, i, at, xf * local);
        renderer.set_interior(scene, i, interior);
    }
}
