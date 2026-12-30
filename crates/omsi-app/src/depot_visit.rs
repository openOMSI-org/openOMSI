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

/// A depot bus as its driver is told it: its name and its plate.
pub(crate) fn told(id: &str) -> String {
    (crate::depot_bus::listed().into_iter())
        .find(|b| b.id == id)
        .map(|b| format!("{} ({})", b.name, b.plate.trim()).replace(" ()", ""))
        .unwrap_or_default()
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
        let Some(queue) = self.session.depot_ids.to_park.as_mut() else {
            let mut buses = self.depot_buses_missing();
            let all = crate::depot_bus::listed().len();
            let here = all - buses.len();
            let shift = self.args.next_shift();
            let wanted = shift.as_ref().and_then(|s| s.depot.clone());
            buses.sort_by_key(|b| Some(&b.0.id) != wanted.as_ref());
            // ("None" is about other players' buses)
            let chosen = Some(self.settings.parked_buses_drawn).filter(|n| *n > 0);
            buses.truncate(crate::on_foot::parked_drawn(
                chosen.unwrap_or(-1),
                w.texture_budget_bytes(),
            ));
            self.service_msg = Some(match &shift {
                Some(s) => (shift_text(s), 15.0),
                None => {
                    let (text, seconds) = depot_text(here + buses.len(), all);
                    (for_these_controls(&text), seconds)
                }
            });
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
            self.session.depot_ids.parking = Some(b.id);
        }
    }
}

fn shift_text(shift: &crate::cli::Args) -> String {
    // (the key first: a bus's name may have a G of its own)
    for_these_controls(&omsi_ui::tr(
        "Your shift: line {line} at {time}. Take {bus}: G at its driver's door, then out through the gate",
    ))
    .replace("{line}", shift.line.as_deref().unwrap_or_default())
    .replace("{time}", shift.departs.as_ref().unwrap_or(&shift.time))
    .replace("{bus}", &told(shift.depot.as_deref().unwrap_or_default()))
}

fn for_these_controls(text: &str) -> String {
    if crate::platform::touch_controls() {
        without_key(text, &omsi_ui::tr("Drive"))
    } else {
        text.to_string()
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

/// The text for a phone: the button's name where the key G stands.
fn without_key(text: &str, button: &str) -> String {
    let key = (text.match_indices('G').map(|(i, _)| i))
        .find(|i| !text[i + 1..].starts_with(|c: char| c.is_ascii_alphabetic()));
    match key {
        Some(i) => format!("{}\"{button}\"{}", &text[..i], &text[i + 1..]),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::without_key;

    #[test]
    fn a_phone_reads_the_button_instead_of_the_key() {
        assert_eq!(
            without_key("der Grafikspeicher fasst. G an einer Fahrertür", "Fahren"),
            "der Grafikspeicher fasst. \"Fahren\" an einer Fahrertür"
        );
        assert_eq!(
            without_key("문에서 G를 누르면", "운전"),
            "문에서 \"운전\"를 누르면"
        );
        assert_eq!(without_key("empty", "Drive"), "empty");
    }
}
