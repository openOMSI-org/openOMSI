//! The police car sent to an accident (`omsi_sim::ai_traffic::police`): which one, and where it
//! may appear unseen.

use super::*;
use crate::scene::World;

/// OMSI 2's own police van: one paint of the VW T3, with the blue light on its roof. (Its
/// police Golf, `ai_vw_golf_2_police.bus`, comes without its meshes.)
const STOCK: &str = "Vehicles/VW_T3/VW_T3_Van.ovh";
/// Places looked at per call and pass.
const PLACES: usize = 200;

/// Whether a vehicle file (below the content folder) or a paint is the police's by its name.
fn is_police(name: &str) -> bool {
    let n = name.to_lowercase();
    ["polic", "poliz", "politi", "gendarm"]
        .iter()
        .any(|w| n.contains(w))
}

fn police_paint(ty: &VehicleType) -> Option<usize> {
    ty.paint_schemes.iter().position(|s| is_police(&s.name))
}

impl Traffic {
    /// The map's own police car, one that drives with its siren on first, or a police paint of
    /// one of its cars.
    fn map_police(&self) -> Option<(Arc<VehicleType>, Option<usize>)> {
        let street = || (self.sim.types.iter()).filter(|t| t.2 == LaneKind::Street);
        let by_file = street()
            .filter(|t| {
                let path = &t.0.def.path;
                let path = path.strip_prefix(&self.sim.root).unwrap_or(path);
                is_police(&path.to_string_lossy())
            })
            .max_by_key(|t| t.0.program.var("TrafficPriority").is_some());
        match by_file {
            Some(t) => Some((t.0.clone(), None)),
            None => street().find_map(|t| Some((t.0.clone(), Some(police_paint(&t.0)?)))),
        }
    }

    fn stock_path(&self) -> std::path::PathBuf {
        omsi_cfg::resolve_path(&self.sim.root, STOCK)
    }

    pub(super) fn has_police(&self) -> bool {
        self.map_police().is_some() || omsi_cfg::vfs::is_file(&self.stock_path())
    }

    fn police_type(&mut self) -> Option<(Arc<VehicleType>, Option<usize>)> {
        if let Some(police) = self.map_police() {
            return Some(police);
        }
        let (root, path) = (self.sim.root.clone(), self.stock_path());
        let ty = (self.sim.trailer_types.entry(path.clone()))
            .or_insert_with(|| match VehicleType::load_ai(&root, &path) {
                Ok(t) => Some(Arc::new(t)),
                Err(e) => {
                    log::warn!("police car {}: {e}", path.display());
                    None
                }
            })
            .clone()?;
        let paint = police_paint(&ty)?;
        Some((ty, Some(paint)))
    }

    /// A police car for each call still waiting for one, where nobody sees it appear.
    pub(super) fn send_police(&mut self, world: &World) {
        for k in self.sim.police.waiting() {
            let Some((ty, paint)) = self.police_type() else {
                self.sim.police.available = false;
                return;
            };
            let ways = self.sim.police_ways(k);
            let way = ways.into_iter().take(PLACES).find(|w| {
                let (p, heading) = self.sim.net.lanes[w.route[0]].at(w.s);
                world.has_ground(p.x, p.y)
                    && self.sim.spawn_gap(p)
                    && self.sim.spawn_clear(&ty, p, heading as f64)
                    && (self.far_off(p) || self.may_appear(world, p))
            });
            let Some(way) = way else { continue };
            let (lane, s) = (way.route[0], way.s);
            let p = self.sim.net.lanes[lane].at(s).0;
            let seed = self.rand();
            let id = self.create_car(
                world,
                p,
                LaneKind::Street,
                lane,
                s,
                ty,
                seed,
                paint.map(Some),
                None,
                None,
                None,
            );
            log::info!("police car {id} sent from ({:.0}, {:.0})", p.x, p.y);
            self.sim.police_sent(k, id, way);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::is_police;

    #[test]
    fn police_cars_are_known_by_their_name() {
        for f in [
            "Vehicles/AI_Cars_S3D_PL_repack/MR6_Peugeot_5008/Car_FR_police.ovh",
            "Polizei",
            "Vehicles/WH_UK_AI_AOL/_Road/_Emergency/policecar_alert.ovh",
            "Vehicles/HC_KIPKW5/ai_hckipkw5_polizei_active.ovh",
            "Vehicles/Skoda_Yeti/Skoda_Yeti_Policja.ovh",
        ] {
            assert!(is_police(f), "{f}");
        }
        assert!(!is_police("Vehicles/VW_Golf_2/AI_VW_Golf_2.bus"));
        assert!(!is_police("Vehicles/MB_T1/ai_mb_t1_rtw.ovh"));
    }
}
