//! OMSI 2's dynamic route arrows (the `nav_dynamic_arrows` setting): the scenery objects
//! `Sceneryobjects\Generic\routearrow_{L,R,dn}_dyn.sco` stand over the junctions of the
//! player's route and `routearrows_busstop.sco` at its stops, each with a text on it. Here
//! the navigator says where the route goes (`Navigator::arrow_spots`) and the objects are put
//! into the world outside the tiles (`World::add_helper_object`), the ones behind the bus
//! taken away. A stop where the map shows an H of its own gets no second one (#3739).

use crate::{TileGpu, World};
use glam::DVec3;
use omsi_render::{Renderer, Scene};

#[derive(Default)]
pub struct RouteArrows {
    /// What stands now: its key and the object.
    placed: Vec<(u64, TileGpu)>,
    /// Seconds to the next look at the route.
    wait: f32,
}

fn sco(kind: &str) -> &'static str {
    match kind {
        "L" => "Sceneryobjects\\Generic\\routearrow_L_dyn.sco",
        "R" => "Sceneryobjects\\Generic\\routearrow_R_dyn.sco",
        "busstop" => "Sceneryobjects\\Generic\\routearrows_busstop.sco",
        _ => "Sceneryobjects\\Generic\\routearrow_dn_dyn.sco",
    }
}

/// Whether a map's own `[helparrow]` object marks a stop, not a way (`routearrow_L.sco`,
/// `routearrows_deadend.sco`).
pub(crate) fn marks_stop(sco: &std::path::Path) -> bool {
    let name = sco
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    !name.starts_with("routearrow") || name.contains("stop")
}

impl RouteArrows {
    /// Twice a second: the arrows of the route ahead stand, the others go.
    pub fn tick(
        &mut self,
        dt: f32,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
        spots: &[(u64, DVec3, f64, &'static str, String)],
    ) {
        self.wait -= dt;
        if self.wait > 0.0 {
            return;
        }
        self.wait = 0.5;
        let spots: Vec<_> = spots
            .iter()
            .filter(|s| s.3 != "busstop" || !world.map_marks_stop(s.1))
            .collect();
        let wanted: Vec<u64> = spots
            .iter()
            .map(|s| s.0 ^ (s.3.len() as u64) << 56)
            .collect();
        // gone: behind the bus, or the route changed
        let mut kept = Vec::with_capacity(self.placed.len());
        for (k, tg) in self.placed.drain(..) {
            if wanted.contains(&k) {
                kept.push((k, tg));
            } else {
                world.remove_helper_object(renderer, scene, tg);
            }
        }
        self.placed = kept;
        for (s, key) in spots.iter().zip(wanted) {
            if self.placed.iter().any(|p| p.0 == key) {
                continue;
            }
            let (_, pos, heading, kind, text) = s;
            // (on the road surface there, not the lane's own height: a lane may lie a few
            // centimetres off it; a stop's helper stands where the stop object stands)
            let z = world
                .walk_height(pos.x, pos.y)
                .filter(|z| *kind != "busstop" && (z - pos.z).abs() < 1.5)
                .unwrap_or(pos.z);
            if let Some(tg) = world.add_helper_object(
                renderer,
                scene,
                sco(kind),
                DVec3::new(pos.x, pos.y, z),
                *heading,
                std::slice::from_ref(text),
            ) {
                if omsi_cfg::flags::OMSI_DEBUG_NAV.is_set() {
                    log::info!(
                        "route arrow {kind} '{text}' at ({:.1}, {:.1}, {:.2}) heading {:.0}",
                        pos.x,
                        pos.y,
                        z,
                        heading
                    );
                }
                self.placed.push((key, tg));
            } else {
                log::warn!(
                    "route arrow {}: the object could not be put down",
                    sco(kind)
                );
            }
        }
    }

    /// Whether any arrow stands.
    pub fn any(&self) -> bool {
        !self.placed.is_empty()
    }

    /// Every arrow goes at once: the setting was switched off (`tick` is no longer called
    /// then, so those standing would stay where they were for good).
    pub fn clear(&mut self, world: &World, renderer: &Renderer, scene: &mut Scene) {
        if omsi_cfg::flags::OMSI_DEBUG_NAV.is_set() {
            log::info!(
                "route arrows: the {} standing taken away",
                self.placed.len()
            );
        }
        for (_, tg) in self.placed.drain(..) {
            world.remove_helper_object(renderer, scene, tg);
        }
        self.wait = 0.0;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_maps_stop_helper_is_told_from_its_arrows() {
        let marks = |f: &str| super::marks_stop(std::path::Path::new(f));
        assert!(marks("Generic/routearrows_busstop.sco") && marks("Town/H_Sign.sco"));
        assert!(!marks("Generic/routearrow_L.sco") && !marks("Generic/RouteArrows_deadend.sco"));
    }
}
