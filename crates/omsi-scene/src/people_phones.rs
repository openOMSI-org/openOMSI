//! People's phones as drawn (`omsi_sim::human::carried::phone`): one mesh for everybody,
//! cases of a few colours, and one of a few pictures on the display, which shines by itself.
//! An instance for everybody who has a phone out, kept for the next when it is put away.

use glam::{DVec3, Mat4};
use omsi_render::{AlphaMode, EmissionLight, MaterialExtra, MaterialId, MeshId, Renderer, Scene};
use omsi_sim::human::carried::phone::{self, CASES, Out};

mod screens;

/// The glass, and a display that is off (linear).
const GLASS: [f32; 4] = [0.006, 0.006, 0.008, 1.0];
/// How bright a display is (1: a lit sign).
const BRIGHT: f32 = 0.55;

/// Somebody's phone: where the pose has it in the body's frame, its instance, and whether
/// its display was off.
#[derive(Default)]
pub struct Phone {
    pub out: Option<Out>,
    pub(crate) drawn: Option<(usize, bool)>,
}

impl Phone {
    /// The instance drawn now and where it is in the body's frame.
    pub(crate) fn part(&self) -> Option<(usize, Mat4)> {
        Some((self.drawn?.0, self.out?.at))
    }
}

struct Made {
    mesh: MeshId,
    cases: Vec<MaterialId>,
    glass: MaterialId,
    pictures: Vec<MaterialId>,
}

/// The mesh and materials, made when first needed, and the instances nobody uses now.
#[derive(Default)]
pub struct Phones {
    made: Option<Made>,
    spare: Vec<usize>,
}

impl Made {
    fn new(renderer: &Renderer, scene: &mut Scene) -> Made {
        // (smooth glass, as the sun shows it)
        let glossy = MaterialExtra {
            specular: [0.5, 0.5, 0.5, 60.0],
            ..Default::default()
        };
        let none = [0.0; 3];
        let mut plain = |c, extra| {
            let opaque = AlphaMode::Opaque;
            renderer.add_material_extra(
                scene, None, opaque, c, false, None, None, None, None, none, extra,
            )
        };
        let cases = CASES
            .map(|c| plain([c[0], c[1], c[2], 1.0], MaterialExtra::default()))
            .to_vec();
        let glass = plain(GLASS, glossy);
        let lit = MaterialExtra {
            emission: Some(EmissionLight {
                color: [1.0; 3],
                scale: BRIGHT,
                ..Default::default()
            }),
            ..glossy
        };
        let pictures = screens::all()
            .iter()
            .map(|img| {
                let tex = Some(renderer.add_texture(scene, img, true));
                // (its light is its own: hardly any of the lamps' is thrown back)
                let c = [0.05, 0.05, 0.05, 1.0];
                let opaque = AlphaMode::Opaque;
                renderer.add_material_extra(
                    scene, tex, opaque, c, false, None, None, None, None, none, lit,
                )
            })
            .collect();
        Made {
            mesh: renderer.add_mesh(scene, &phone::mesh()),
            cases,
            glass,
            pictures,
        }
    }

    /// The display of person `id`'s phone.
    fn display(&self, id: u32, off: bool) -> MaterialId {
        match off {
            true => self.glass,
            false => self.pictures[phone::look(id, self.pictures.len()).1],
        }
    }
}

impl Phones {
    fn take(&mut self, renderer: &Renderer, scene: &mut Scene, id: u32, off: bool) -> usize {
        let made = self.made.get_or_insert_with(|| Made::new(renderer, scene));
        let case = made.cases[phone::look(id, 1).0];
        let mats = [case, made.glass, made.display(id, off)];
        if let Some(i) = self.spare.pop() {
            for (slot, m) in mats.into_iter().enumerate() {
                renderer.set_material(scene, i, slot, m);
            }
            return i;
        }
        let mats = mats.to_vec();
        let i = renderer.add_instance(scene, made.mesh, DVec3::ZERO, Mat4::IDENTITY, mats);
        renderer.set_object_culling(scene, i, 0.09, 1.0, false);
        i
    }

    /// Put away: hidden (`hidden`) and kept for the next person.
    pub fn give_back(&mut self, p: &mut Phone, hidden: &mut Vec<usize>) {
        if let Some((i, _)) = p.drawn.take() {
            hidden.push(i);
            self.spare.push(i);
        }
    }

    /// Draw person `id`'s phone where the pose put it: the body drawn at a place, turned, and
    /// lit by the bus's lamps (`body`).
    pub fn place(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        id: u32,
        p: &mut Phone,
        (at, xf, interior): (DVec3, Mat4, f32),
        hidden: &mut Vec<usize>,
    ) {
        let Some(out) = p.out else {
            self.give_back(p, hidden);
            return;
        };
        let i = match p.drawn {
            Some((i, off)) => {
                if off != out.calls {
                    if let Some(made) = &self.made {
                        renderer.set_material(scene, i, 2, made.display(id, out.calls));
                    }
                }
                i
            }
            None => {
                let i = self.take(renderer, scene, id, out.calls);
                hidden.retain(|h| *h != i);
                renderer.set_params(scene, i, &[], true, &[]);
                i
            }
        };
        p.drawn = Some((i, out.calls));
        renderer.set_transform(scene, i, at, xf * out.at);
        renderer.set_interior(scene, i, interior);
    }
}
