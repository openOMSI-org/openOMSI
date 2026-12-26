//! A train's cars in the traffic table. A row is one vehicle, and whoever shows it couples to it
//! what its file couples (`[couple_back]`): a tram, a unit, an articulated bus. A `.zug` puts
//! more cars behind that, which no file names: each of those has a row of its own, whose look
//! says so and to which nothing is coupled.

use crate::mirror::relative_file;
use omsi_net::traffic_table::{Kind, Look, Meta, Row, TrafficTable};
use omsi_sim::VehicleInstance;
use omsi_sim::ai_traffic::TrafficSim;
use omsi_sim::vehicle::TrailerPart;
use std::path::Path;

/// Before the file of a car that stands alone (`Look::file`; no file name has it: a game that
/// does not know it finds no such vehicle, and leaves the car out).
const ALONE: char = '|';
/// Where the place in the train starts in a row's key, above the car's id.
const PLACE_SHIFT: u32 = 48;

/// A look's file, and whether the vehicle stands alone (nothing is to be coupled to it).
pub fn file_of(look: &Look) -> (&str, bool) {
    match look.file.strip_prefix(ALONE) {
        Some(file) => (file, true),
        None => (&look.file, false),
    }
}

/// The id of the AI car a row's key belongs to.
pub fn car_of(key: u64) -> u64 {
    key & ((1 << PLACE_SHIFT) - 1)
}

/// Write the cars the trains' first ones do not couple by their files, once those have their own
/// rows. `meta`: what a train shows; `refresh`: look at it again.
pub fn write_trains(
    table: &mut TrafficTable,
    traffic: &mut TrafficSim,
    root: &Path,
    refresh: bool,
    meta: impl Fn(&VehicleInstance) -> Meta,
) {
    for ci in 0..traffic.cars.len() {
        let car = &traffic.cars[ci];
        if !car.is_rail() || car.vehicle.trailers.is_empty() {
            continue;
        }
        let Some(lead) = table.id_of(car.id).and_then(|id| table.get(id)) else {
            continue;
        };
        let lead = lead.row;
        let ty = car.vehicle.ty.clone();
        let own = traffic.trailer_chain(&ty);
        let car = &traffic.cars[ci];
        let known = own
            .iter()
            .zip(&car.vehicle.trailers)
            .take_while(|((ty, reversed), t)| {
                *reversed == t.reversed && ty.def.path == t.ty.def.path
            })
            .count();
        for (k, t) in car.vehicle.trailers.iter().enumerate().skip(known) {
            let key = car.id | (k as u64 + 1) << PLACE_SHIFT;
            let file = format!("{ALONE}{}", relative_file(&t.ty.def.path, root));
            renew(table, key, &file);
            let paint = car.scheme.and_then(|s| t.ty.paint_schemes.get(s));
            let look = || Look {
                file,
                scheme: car
                    .scheme
                    .filter(|_| paint.is_some())
                    .map(|s| s.min(254) as u8),
                paint: paint.map(|p| p.name.clone()).unwrap_or_default(),
            };
            let shown = || {
                if car.is_bus() {
                    meta(&car.vehicle)
                } else {
                    Meta::default()
                }
            };
            let id = table.upsert(key, Kind::Rail, look, shown, row_of(t, lead));
            if let Some(id) = id.filter(|_| refresh) {
                table.set_meta(id, &shown());
            }
        }
    }
}

/// The row of car `t` of the train whose first one's is `lead`: one turned round goes backwards.
fn row_of(t: &TrailerPart, lead: Row) -> Row {
    let (pitch, bank) = t.tilt();
    let (turned, way) = if t.reversed { (180.0, -1) } else { (0.0, 1) };
    let at = Row::from_state(
        t.position.to_array(),
        t.heading + turned,
        f64::from(way) * f64::from(pitch),
        f64::from(way) * f64::from(bank),
        0.0,
        0.0,
        0,
        false,
        false,
        0,
    );
    Row {
        speed: lead.speed * way as i16,
        flags: lead.flags,
        ..at
    }
}

/// The vehicle of row `key` may have been replaced (a train turned round is led by its last
/// car): a row of another file is over, and a new one begins.
pub fn renew(table: &mut TrafficTable, key: u64, file: &str) {
    let shown = table.id_of(key).and_then(|id| table.get(id));
    let same = shown
        .and_then(|slot| table.look(slot.look))
        .is_none_or(|look| look.file == file);
    if !same {
        table.remove(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trains_further_cars_are_told_from_its_first() {
        let look = |file: &str| Look {
            file: file.into(),
            ..Default::default()
        };
        assert_eq!(file_of(&look("Trains/a.bus")), ("Trains/a.bus", false));
        assert_eq!(file_of(&look("|Trains/a.bus")), ("Trains/a.bus", true));
        assert_eq!(car_of(77), 77);
        assert_eq!(car_of(77 | 3 << PLACE_SHIFT), 77);
    }

    #[test]
    fn a_row_begins_anew_when_another_car_takes_its_place() {
        let mut table = TrafficTable::default();
        let look = || Look {
            file: "a.bus".into(),
            ..Default::default()
        };
        let row = Row::from_state([0.0; 3], 0.0, 0.0, 0.0, 0.0, 0.0, 0, false, false, 0);
        table.upsert(5, Kind::Rail, look, Meta::default, row);
        renew(&mut table, 5, "a.bus");
        assert!(table.id_of(5).is_some(), "the same car");
        renew(&mut table, 5, "b.bus");
        assert!(table.id_of(5).is_none(), "another one");
    }
}
