//! A visit to the depot: on a map with `[openomsi_bays]` the player's own buses stand in them.

use crate::app::App;
use omsi_launcher_lib::{campaign, depot::DepotBus};
use omsi_map::global::Bay;

/// How near a vehicle's middle takes a bay (m).
const TAKEN: f64 = 2.5;

/// The shortest bay that holds a vehicle `length` metres long, else the longest there is.
pub(crate) fn bay_for(free: &[Bay], length: f64) -> Option<&Bay> {
    let by_length = |a: &&Bay, b: &&Bay| a.length.total_cmp(&b.length);
    free.iter()
        .filter(|b| b.length >= length)
        .min_by(by_length)
        .or_else(|| {
            let longest = free.iter().max_by(by_length)?.length;
            free.iter().find(|b| b.length == longest)
        })
}

/// The free bays a bus may have: the workshop's for one out of order, while there are any.
fn free_bays(bays: &[Bay], taken: &[[f64; 2]], broken: bool) -> Vec<Bay> {
    let free = |workshop: bool| -> Vec<Bay> {
        bays.iter()
            .filter(|b| b.workshop == workshop)
            .filter(|b| {
                !taken
                    .iter()
                    .any(|t| (t[0] - b.pos[0]).hypot(t[1] - b.pos[1]) < TAKEN)
            })
            .cloned()
            .collect()
    };
    let own = free(broken);
    if own.is_empty() { free(!broken) } else { own }
}

/// What the signs of the player's depot say: their company of the career, else openOMSI.
pub(crate) fn company_name() -> String {
    let firm = campaign::load().ok().flatten().and_then(|c| c.firm);
    firm.and_then(|f| {
        let all = omsi_launcher_lib::company::load().ok()?.companies;
        Some(all.into_iter().find(|c| c.id == f.company)?.name)
    })
    .filter(|n| !n.trim().is_empty())
    .unwrap_or_else(|| "openOMSI".into())
}

/// The depot's buses to show, the last driven first, each with whether it is out of order;
/// `here`: the ids of those in the world already.
fn fleet(here: &[&str]) -> Vec<(DepotBus, bool)> {
    let career = campaign::load().ok().flatten().and_then(|c| c.firm);
    let broken: Vec<String> = (career.iter().flat_map(|f| &f.buses))
        .filter(|b| b.broken)
        .map(|b| b.depot_bus.clone())
        .collect();
    let mut buses = crate::depot_bus::listed();
    buses.retain(|b| !here.contains(&b.id.as_str()));
    buses.sort_by_key(|b| std::cmp::Reverse(b.last_used.max(b.added)));
    (buses.into_iter())
        .map(|b| {
            let out = broken.contains(&b.id) || !b.faults().is_empty();
            (b, out)
        })
        .collect()
}

/// The depot bus a vehicle of a saved session is: a situation keeps its plate, not its id.
fn known_again(v: &omsi_sim::VehicleInstance) -> Option<String> {
    let plate = v.ident();
    (crate::depot_bus::listed().into_iter())
        .find(|b| {
            !b.plate.trim().is_empty()
                && b.plate.trim() == plate.trim()
                && crate::depot_bus::is_this_bus(v, &b.bus)
        })
        .map(|b| b.id)
}

impl App {
    /// The vehicles a saved session keeps: on the depot's own map its buses come by
    /// themselves, their wear was written when they were left.
    pub(crate) fn placed_to_save(&self) -> Vec<&crate::Player> {
        let depot = (self.world.as_ref()).is_some_and(|w| !w.global.bays.is_empty());
        self.placed_but_standing(depot)
    }

    pub(crate) fn placed_but_standing(&self, depot: bool) -> Vec<&crate::Player> {
        let standing = &self.session.depot_ids.standing;
        (self.session.placed.iter())
            .filter(|q| !depot || !standing.iter().any(|s| s.0 == q.uid))
            .collect()
    }

    /// The buses of the depot that are not in the world yet.
    pub(crate) fn depot_buses_missing(&mut self) -> Vec<(DepotBus, bool)> {
        if let (None, Some(p)) = (&self.args.depot, self.player.as_ref()) {
            self.args.depot = known_again(&p.vehicle);
        }
        let driven = self.args.depot.as_deref().filter(|_| self.player.is_some());
        let here: Vec<&str> = self.session.depot_ids.here().chain(driven).collect();
        fleet(&here)
    }

    /// The buses of the depot come to their bays one after the other, each read on a worker
    /// thread, as many as the textures' budget holds.
    pub(crate) fn park_depot_buses(&mut self) {
        let Some(w) = self.world.clone() else { return };
        if w.global.bays.is_empty() || self.net.lan.is_some() {
            self.session.depot_ids.to_park = None;
            return;
        }
        if self.args.on_foot || self.menus.pending_placement.is_some() {
            return;
        }
        let ids = &mut self.session.depot_ids;
        if let (Some(b), Some(q)) = (ids.parking.take(), self.session.placed.last()) {
            let known = ids.standing.iter().any(|s| s.0 == q.uid);
            if !known && crate::depot_bus::is_this_bus(&q.vehicle, &b.bus) {
                ids.standing.push((q.uid, b.id));
            }
        }
        let Some(queue) = ids.to_park.as_mut() else {
            let mut buses = self.depot_buses_missing();
            let all = crate::depot_bus::listed().len();
            let here = all - buses.len();
            // ("None" is about other players' buses)
            let chosen = Some(self.settings.parked_buses_drawn).filter(|n| *n > 0);
            buses.truncate(crate::on_foot::parked_drawn(
                chosen.unwrap_or(-1),
                w.texture_budget_bytes(),
            ));
            let (text, seconds) = depot_text(here + buses.len(), all);
            self.service_msg = Some((text, seconds));
            self.session.depot_ids.to_park = Some(buses.into());
            return;
        };
        let Some((b, broken)) = queue.pop_front() else {
            return;
        };
        // (taken from the list of vehicles meanwhile)
        let driven = self.args.depot.as_ref() == Some(&b.id);
        if driven || self.session.depot_ids.here().any(|id| id == b.id) {
            return;
        }
        let taken: Vec<[f64; 2]> = (self.session.placed.iter())
            .chain(self.player.as_ref())
            .map(|p| [p.vehicle.position.x, p.vehicle.position.y])
            .collect();
        let bays = free_bays(&w.global.bays, &taken, broken);
        if bays.is_empty() {
            return;
        }
        let msg = self.service_msg.take();
        self.place_vehicle(
            &b.bus,
            Some(b.paint.clone()).filter(|p| !p.trim().is_empty()),
            None,
        );
        self.service_msg = msg;
        if let Some(pending) = self.menus.pending_placement.as_mut() {
            pending.args.number = Some(b.number.clone()).filter(|n| !n.trim().is_empty());
            pending.args.plate = Some(b.plate.clone()).filter(|n| !n.trim().is_empty());
            pending.args.depot = Some(b.id.clone());
            pending.bays = bays;
            self.session.depot_ids.parking = Some(b);
        }
    }
}

fn depot_text(shown: usize, all: usize) -> (String, f32) {
    let tr = |text: &str| {
        omsi_ui::i18n::tr_fill(
            text,
            &[("{shown}", &shown.to_string()), ("{all}", &all.to_string())],
        )
    };
    if all == 0 {
        (
            tr("Your depot is empty: buses are added on the launcher's Depot page"),
            10.0,
        )
    } else if shown < all {
        (
            tr(
                "Your depot: {shown} of your {all} buses stand here, as many as the graphics memory holds. G at a driver's door to drive one",
            ),
            10.0,
        )
    } else {
        (
            tr("Your depot: G at a bus's driver's door to drive it"),
            8.0,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bay(x: f64, length: f64, workshop: bool) -> Bay {
        Bay {
            pos: [x, 0.0, 0.0],
            heading: 0.0,
            length,
            workshop,
        }
    }

    #[test]
    fn a_bus_gets_the_shortest_free_bay_that_holds_it() {
        let bays = [
            bay(0.0, 19.0, false),
            bay(4.0, 13.5, false),
            bay(8.0, 13.5, false),
            bay(50.0, 14.0, true),
        ];
        let at = |taken: &[[f64; 2]], broken, length| {
            bay_for(&free_bays(&bays, taken, broken), length).map(|b| b.pos[0])
        };
        assert_eq!(at(&[], false, 12.0), Some(4.0));
        assert_eq!(at(&[[4.1, 0.2]], false, 12.0), Some(8.0));
        assert_eq!(at(&[], false, 18.0), Some(0.0));
        assert_eq!(
            at(&[], false, 25.0),
            Some(0.0),
            "too long for all: the longest"
        );
        assert_eq!(at(&[], true, 12.0), Some(50.0), "before the workshop");
        assert_eq!(
            at(&[[50.0, 0.0]], true, 12.0),
            Some(4.0),
            "the workshop is full"
        );
        assert_eq!(
            at(&[[0.0; 2], [4.0, 0.0], [8.0, 0.0], [50.0, 0.0]], false, 9.0),
            None
        );
    }
}
