//! Lost property (#5337), the game's part: the things on the seats drawn, picked up with a
//! click by the driver walking through the bus, and handed in at the end of the duty.

use super::*;
use omsi_scene::plugin_meshes::{Mesh, MeshKey, PluginMeshes};
use omsi_sim::people::lost_property::{LostKind, LostNews, LostThing, shape};
use omsi_ui::i18n::tr_fill;
use omsi_ui::tr;

#[derive(Default)]
pub(crate) struct LostDrawn {
    meshes: PluginMeshes,
    /// The things drawn, and the state of the list they were drawn from.
    shown: Vec<u64>,
    changed: u64,
}

fn name(kind: LostKind) -> std::borrow::Cow<'static, str> {
    match kind {
        LostKind::Umbrella => tr("Umbrella"),
        LostKind::Bag => tr("Bag"),
        LostKind::Phone => tr("Phone"),
    }
}

fn mesh(t: &LostThing) -> Mesh {
    let s = shape(t);
    Mesh {
        positions: s.positions,
        normals: s.normals,
        uvs: Vec::new(),
        indices: s.indices,
        color: s.color,
        on_bus: true,
        origin: [0.0; 3],
        rotation: [0.0; 3],
        two_sided: true,
        texture: None,
        glow: false,
    }
}

impl App {
    /// Once a frame, before the picture.
    pub(crate) fn lost_property_frame(&mut self) {
        // (after the last trip, and without a duty, what is found is handed in at once)
        let last =
            |d: &crate::schedule::PlayerDuty| d.trip_done() && d.trip_index + 1 >= d.trips.len();
        let over = self.session.duty.as_ref().is_none_or(last);
        let Some(h) = self.session.humans.as_mut() else {
            return;
        };
        if let Some(news) = h.lost.take_news() {
            let text = match news {
                LostNews::Asked(k) => tr_fill(
                    "Somebody asks for a thing they lost: {thing}",
                    &[("{thing}", &name(k))],
                ),
                LostNews::Returned(k) => {
                    self.session.career.lost_found += 1;
                    tr_fill("Its owner has it back: {thing}", &[("{thing}", &name(k))])
                }
            };
            self.service_msg = Some((text, 8.0));
        }
        if over {
            let n = h.lost.hand_in() as i32;
            if n > 0 {
                self.session.career.lost_found += n;
                let text = tr("Lost property handed in");
                self.service_msg = Some((format!("{text}: {n}"), 6.0));
            }
        }
        let drawn = &mut self.menus.game_panels.lost;
        if h.lost.things.is_empty() && drawn.shown.is_empty() {
            return;
        }
        let (Some(r), Some(scene)) = (self.renderer.as_ref(), self.scene.as_mut()) else {
            return;
        };
        let anew = std::mem::replace(&mut drawn.changed, h.lost.changed) != h.lost.changed;
        let lying: Vec<&LostThing> = h.lost.things.iter().filter(|t| !t.found).collect();
        let shown = &mut drawn.shown;
        let changes = |all: bool| -> Vec<(MeshKey, Option<Mesh>)> {
            if !all && !anew {
                return Vec::new();
            }
            let key = |id: u64| (id, String::new());
            let gone = shown.iter().filter(|id| lying.iter().all(|t| t.id != **id));
            let mut out: Vec<_> = gone.map(|id| (key(*id), None)).collect();
            out.extend(lying.iter().map(|t| (key(t.id), Some(mesh(t)))));
            *shown = lying.iter().map(|t| t.id).collect();
            out
        };
        let bus = self.player.as_ref().map(|p| &p.vehicle);
        drawn.meshes.sync(changes, bus, r, scene);
    }

    /// The left button over a thing somebody left, the player walking about in their own bus:
    /// they pick it up. True when it was one.
    pub(crate) fn pick_up_lost_property(&mut self) -> bool {
        if self.foot_bus() != Some(crate::humans::BusId::Player) {
            return false;
        }
        let ray = self.cursor_ray_now();
        let (Some((o, d, _)), Some(p), Some(h)) = (
            ray,
            self.player.as_ref(),
            self.session
                .humans
                .as_mut()
                .filter(|h| !h.lost.things.is_empty()),
        ) else {
            return false;
        };
        let back = p.vehicle.body_rotation().inverse();
        let eye = back.transform_point3((o - p.vehicle.position).as_vec3());
        let seen = h.lost.seen(eye, back.transform_vector3(d));
        let Some(kind) = seen.and_then(|id| h.lost.pick_up(id)) else {
            return false;
        };
        let text = tr_fill("Found: {thing}", &[("{thing}", &name(kind))]);
        self.service_msg = Some((text, 4.0));
        true
    }
}
