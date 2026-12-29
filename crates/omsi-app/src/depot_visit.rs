//! A visit to the depot: on a map with `[openomsi_bays]` the player's own buses stand in them.

use crate::app::App;
use omsi_launcher_lib::{campaign::depot_fleet, depot::DepotBus};
use omsi_map::bays::free_bays;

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
        depot_fleet(&here)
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
