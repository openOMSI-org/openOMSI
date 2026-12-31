//! Coupled vehicles: trailers, rear sections and the cars of a train.

use super::*;
use crate::scene::World;
use omsi_sim::texttex::FontLibrary;
use parking_lot::Mutex;

/// The fonts of the coupled parts' own `[texttexture]`s, which read the leading vehicle's
/// strings (`TrailerPart::update_text_textures`).
pub(crate) fn load_part_fonts(fonts: &Mutex<FontLibrary>, vehicle: &mut VehicleInstance) {
    for t in vehicle.trailers.iter_mut() {
        t.init_text_textures(&mut fonts.lock(), &|p| {
            omsi_texture::decode_file(p)
                .ok()
                .map(|i| (i.width, i.height, i.rgba))
        });
    }
}

impl Traffic {
    /// Attach explicitly listed cars (a `.zug` train): (type, reversed).
    pub fn attach_cars(&mut self, world: &World, car: usize, cars: &[(Arc<VehicleType>, bool)]) {
        let c = &mut self.sim.cars[car];
        for (t, rev) in cars {
            self.events.push(TrafficEvent::TrailerAdded {
                id: c.id,
                ty: t.clone(),
            });
            c.vehicle.attach_trailer_ex(t.clone(), *rev);
        }
        load_part_fonts(&world.fonts, &mut c.vehicle);
    }

    /// Attach the `[couple_back]` chain of `vehicle` to it; returns the parts' types with
    /// the paint each is drawn in (`scheme` where the part has it), for its renders.
    pub(crate) fn attach_trailers(
        &mut self,
        vehicle: &mut VehicleInstance,
        scheme: Option<usize>,
    ) -> Vec<(Arc<VehicleType>, Option<usize>)> {
        let mut parts = Vec::new();
        let ty = vehicle.ty.clone();
        for (t, rev) in self.trailer_chain(&ty) {
            parts.push((t.clone(), scheme.filter(|i| *i < t.paint_schemes.len())));
            vehicle.attach_trailer_ex(t, rev);
        }
        parts
    }

    /// Couple `cars` behind car `ci` instead of the ones it has (a train made up anew).
    pub(crate) fn set_trailers(
        &mut self,
        world: &World,
        ci: usize,
        cars: &[(Arc<VehicleType>, bool)],
    ) {
        let c = &mut self.sim.cars[ci];
        self.events
            .push(TrafficEvent::TrailersReleased { id: c.id });
        c.vehicle.trailers.clear();
        self.attach_cars(world, ci, cars);
    }

    /// Turn train `ci` round as Omsi.exe does for a trip whose `[trainreverse]` differs from
    /// how the train stands (0x613a98): the whole consist the other way, its last car
    /// leading - here the vehicle that drives is made anew as that car, standing where it
    /// stands (at `s` on `lane`, which runs the new way), and the others coupled behind it
    /// in the opposite order, each turned round. `behind`: the lanes the train has behind
    /// it now, nearest last, for the track its cars stand on. The car keeps its id and its
    /// service.
    pub(crate) fn turn_train(
        &mut self,
        world: &World,
        ci: usize,
        lane: usize,
        s: f32,
        behind: &[usize],
        reversed: bool,
    ) {
        let cars = self.sim.consist_turned(ci);
        let Some((lead, lead_turned)) = cars.first().cloned() else {
            return;
        };
        if lead_turned {
            // (a lead car turned round is drawn facing the way: none of the stock trains has one)
            log::debug!(
                "train {}: its last car leads turned round",
                self.sim.cars[ci].id
            );
        }
        let (id, seed, scheme) = (
            self.sim.cars[ci].id,
            self.sim.cars[ci].seed,
            self.sim.cars[ci].scheme,
        );
        // (where its cars stood, front to back: they stand there still, the other way round)
        let before: Vec<DVec3> = std::iter::once(self.sim.cars[ci].vehicle.position)
            .chain(
                self.sim.cars[ci]
                    .vehicle
                    .trailers
                    .iter()
                    .map(|t| t.position),
            )
            .collect();
        let center = self.sim.viewer.map(|v| v.pos).unwrap_or_default();
        let kind = self.sim.net.lanes[lane].kind;
        // (the new car takes the id: the old one's renders are let go once it is replaced)
        self.events.push(TrafficEvent::Detached { id });
        self.create_car(
            world,
            center,
            kind,
            lane,
            s,
            lead,
            seed,
            Some(scheme),
            Some(id),
            Some(0.0),
            None,
        );
        let Some(new) = self.sim.cars.pop() else {
            return;
        };
        let old = self.sim.lead_with(ci, new, reversed);
        self.drop_sounds(old.id);
        self.events.push(TrafficEvent::DetachedReleased { id });
        self.set_trailers(world, ci, &cars[1..]);
        self.sim.stand_on_track(ci, behind);
        let c = &self.sim.cars[ci];
        let after: Vec<DVec3> = std::iter::once(c.vehicle.position)
            .chain(c.vehicle.trailers.iter().map(|t| t.position))
            .collect();
        let moved = before
            .iter()
            .rev()
            .zip(&after)
            .map(|(a, b)| (*a - *b).truncate().length())
            .fold(0.0f64, f64::max);
        log::info!(
            "train {id} turned round: {} (its cars {:.1} m at most from where they stood)",
            std::iter::once(&c.vehicle.ty)
                .chain(c.vehicle.trailers.iter().map(|t| &t.ty))
                .map(|t| t
                    .def
                    .path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string())
                .collect::<Vec<_>>()
                .join(" + "),
            moved
        );
    }
}
