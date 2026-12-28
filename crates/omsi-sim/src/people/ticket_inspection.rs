//! Random ticket inspections during the player's active timetable service.

use super::*;

#[derive(Default)]
pub(crate) struct TicketInspection {
    duty: Option<(String, f64)>,
    stop: Option<(i64, String)>,
    inspector: Option<u32>,
    completed: bool,
}

impl TicketInspection {
    fn matches(&self, trip: &DutyTrip) -> bool {
        self.duty
            .as_ref()
            .is_some_and(|(name, departure)| name == &trip.name && *departure == trip.departure)
    }

    /// A new trip, the duty due at its stop of index `at` (later than the first on a duty
    /// resumed from a save).
    fn begin(&mut self, trip: &DutyTrip, at: usize, draw: u64) {
        self.duty = Some((trip.name.clone(), trip.departure));
        self.stop = choose_inspection_stop(trip, at, draw);
        self.inspector = None;
        self.completed = false;
    }

    /// The stop the inspectors board at, while they still have to (no copy of its name).
    fn pending(&self) -> Option<(i64, &str)> {
        if self.completed {
            None
        } else {
            self.stop
                .as_ref()
                .map(|(stop, name)| (*stop, name.as_str()))
        }
    }

    fn reset(&mut self) {
        *self = Self::default();
    }
}

/// The stop the inspectors board at: one where the bus stops, between the first and the
/// last, and not before stop `at`, the one the duty is due at (a duty resumed from a save
/// is partway through).
fn choose_inspection_stop(trip: &DutyTrip, at: usize, draw: u64) -> Option<(i64, String)> {
    let candidates: Vec<_> = trip
        .stops
        .iter()
        .enumerate()
        .filter(|(index, (_, _, stops))| {
            *index >= at && *index > 0 && *index + 1 < trip.stops.len() && *stops
        })
        .map(|(_, (id, name, _))| (*id, name.clone()))
        .collect();
    (!candidates.is_empty()).then(|| candidates[(draw % candidates.len() as u64) as usize].clone())
}

fn is_seated_rider(pax: &Pax, seats: &[Seat]) -> bool {
    pax.inside == Some(BusId::Player)
        && pax.task == Task::SittingInBus
        && pax
            .seat
            .and_then(|seat| seats.get(seat))
            .is_some_and(|seat| seat.seated)
}

impl PeopleSim {
    pub(super) fn check_ticket_inspection(
        &mut self,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
        world: &dyn World,
        remove: &mut Vec<usize>,
    ) {
        // (no inspectors where nobody rides: passengers off, or a client's mirror)
        if self.avatar_only || self.mirror {
            self.abandon_inspector(remove);
            self.ticket_inspection.reset();
            return;
        }
        // (the trip is looked at where it is; copied nowhere, and only a new one is drawn for)
        let same = match self.duty.as_ref() {
            Some((trip, _, done)) if trip.public && !*done => self.ticket_inspection.matches(trip),
            _ => {
                self.abandon_inspector(remove);
                self.ticket_inspection.reset();
                return;
            }
        };
        if !same {
            self.abandon_inspector(remove);
            let draw = self.rand();
            if let Some((trip, at, _)) = self.duty.as_ref() {
                self.ticket_inspection.begin(trip, *at, draw);
            }
        }
        let Some((stop, _)) = self.ticket_inspection.pending() else {
            return;
        };
        let Some(bus) = bus_ix.get(&BusId::Player).map(|index| &buses[*index]) else {
            self.abandon_inspector(remove);
            self.ticket_inspection.completed = true;
            return;
        };
        let at_stop = bus.speed.abs() < 0.5 && self.in_stop_box(stop, BusId::Player);
        if let Some(id) = self.ticket_inspection.inspector {
            if !at_stop {
                if let Some(index) = self.people.iter().position(|person| person.id == id) {
                    if self.pax(index).is_some_and(|p| p.inside.is_some()) {
                        self.pax_mut(index).unwrap().is_inspector = false;
                    } else if !remove.contains(&index) {
                        remove.push(index);
                    }
                }
                self.ticket_inspection.inspector = None;
                self.ticket_inspection.completed = true;
            }
            return;
        }
        if !at_stop || !bus.entry_open.iter().any(|open| *open) {
            return;
        }

        let Some(stop_record) = self.stops.get(&stop) else {
            return;
        };
        let position = stop_record.gather;
        let heading = stop_record.heading.to_radians();
        let mut pax = Pax::new(1.1 + (self.rand_f() * 0.4 - 0.2) as f32, self.rand_f());
        pax.pos = position;
        pax.yaw = heading;
        pax.bus = Some(BusId::Player);
        pax.stop = Some(stop);
        pax.is_inspector = true;
        let Some(index) = self.spawn(
            world,
            position,
            heading.to_degrees(),
            State::Pax(Box::new(pax)),
        ) else {
            return;
        };
        self.set_task(index, Task::ToBus, buses, bus_ix, world);
        self.ticket_inspection.inspector = Some(self.people[index].id);
    }

    pub(super) fn finish_ticket_inspection(
        &mut self,
        buses: &[BusNow],
        bus_ix: &HashMap<BusId, usize>,
        world: &dyn World,
    ) {
        let Some((stop, _)) = self.ticket_inspection.pending() else {
            return;
        };
        let Some(id) = self.ticket_inspection.inspector else {
            return;
        };
        let Some(index) = self.people.iter().position(|person| person.id == id) else {
            self.ticket_inspection.completed = true;
            return;
        };
        let Some(pax) = self.pax(index) else {
            self.ticket_inspection.completed = true;
            return;
        };
        if pax.inside != Some(BusId::Player)
            || !matches!(pax.task, Task::InBusToPlace | Task::SittingInBus)
        {
            return;
        }
        let Some(bus) = bus_ix.get(&BusId::Player).map(|k| &buses[*k]) else {
            return;
        };
        if bus.speed.abs() >= 0.5
            || !bus.exit_open.iter().any(|open| *open)
            || !self.in_stop_box(stop, BusId::Player)
        {
            return;
        }

        let riders: Vec<usize> = self
            .people
            .iter()
            .enumerate()
            .filter_map(|(index, person)| match &person.state {
                State::Pax(p) if person.id != id && is_seated_rider(p, &bus.cabin.seats) => {
                    Some(index)
                }
                _ => None,
            })
            .collect();
        let someone_left = !riders.is_empty();
        if someone_left {
            let rider = riders[(self.rand() % riders.len() as u64) as usize];
            self.set_task(rider, Task::InBusToExit, buses, bus_ix, world);
        }
        let seat = {
            let inspector = self.pax_mut(index).unwrap();
            inspector.is_inspector = false;
            inspector.seat.take()
        };
        if let Some(seat) = seat {
            self.free_seat(BusId::Player, seat);
        }
        self.set_task(index, Task::InBusToExit, buses, bus_ix, world);
        self.ticket_inspection.completed = true;
        // (a fixed line: the app translates it, `app.yml`)
        self.message = Some(
            if someone_left {
                "Ticket inspectors boarded. A passenger was asked to leave."
            } else {
                "Ticket inspectors boarded."
            }
            .to_owned(),
        );
    }

    fn abandon_inspector(&mut self, remove: &mut Vec<usize>) {
        let Some(id) = self.ticket_inspection.inspector else {
            return;
        };
        if let Some(index) = self.people.iter().position(|person| person.id == id) {
            if self.pax(index).is_some_and(|p| p.inside.is_some()) {
                self.pax_mut(index).unwrap().is_inspector = false;
            } else if !remove.contains(&index) {
                remove.push(index);
            }
        }
        self.ticket_inspection.inspector = None;
    }
}

#[cfg(test)]
mod tests {
    use super::super::ticket_hook_tests::{boarding, human_type, player_bus};
    use super::*;

    fn trip() -> DutyTrip {
        DutyTrip {
            name: "R1".into(),
            departure: 3600.0,
            terminus: "End".into(),
            public: true,
            stops: vec![
                (1, "Start".into(), true),
                (2, "Pass-through".into(), false),
                (3, "Middle".into(), true),
                (4, "Middle 2".into(), true),
                (5, "End".into(), true),
            ],
            previous_terminus: None,
            previous_end: None,
            next_trip: None,
        }
    }

    #[test]
    fn inspection_stop_is_a_random_stop_after_the_service_starts() {
        let trip = trip();
        assert_eq!(
            choose_inspection_stop(&trip, 0, 0),
            Some((3, "Middle".into()))
        );
        assert_eq!(
            choose_inspection_stop(&trip, 0, 1),
            Some((4, "Middle 2".into()))
        );
    }

    /// A duty resumed from a save partway through its trip: only stops still ahead.
    #[test]
    fn a_resumed_duty_draws_only_from_the_stops_ahead() {
        let trip = trip();
        for draw in 0..4 {
            assert_eq!(
                choose_inspection_stop(&trip, 3, draw),
                Some((4, "Middle 2".into())),
                "draw {draw}"
            );
        }
        assert_eq!(
            choose_inspection_stop(&trip, 4, 0),
            None,
            "at the last stop"
        );
    }

    #[test]
    fn a_trip_without_a_later_stopping_point_has_no_inspection_stop() {
        let mut trip = trip();
        trip.stops.truncate(3);
        assert_eq!(choose_inspection_stop(&trip, 0, 0), None);
    }

    #[test]
    fn a_completed_inspection_does_not_repeat_during_the_same_trip() {
        let trip = trip();
        let mut inspection = TicketInspection::default();
        inspection.begin(&trip, 0, 0);
        assert!(inspection.matches(&trip));
        assert!(inspection.pending().is_some());

        inspection.completed = true;
        assert_eq!(inspection.pending(), None);
    }

    #[test]
    fn inspection_only_selects_riders_in_seated_places() {
        let seat = |seated| Seat {
            pos: Vec3::ZERO,
            floor: Vec3::ZERO,
            rot: 0.0,
            seated,
            height: if seated { 0.45 } else { 0.0 },
            omsi_seat: 0,
            switch_var: None,
            taken_var: None,
            group: 0,
            wheelchair: false,
            preferential: false,
            part: 0,
        };
        let seats = [seat(true), seat(false)];
        let mut pax = Pax::new(1.1, 0.5);
        pax.inside = Some(BusId::Player);
        pax.task = Task::SittingInBus;
        pax.seat = Some(0);
        assert!(is_seated_rider(&pax, &seats));

        pax.seat = Some(1);
        assert!(!is_seated_rider(&pax, &seats));
        pax.seat = None;
        assert!(!is_seated_rider(&pax, &seats));
    }

    #[test]
    fn inspector_starts_alighting_from_its_current_position() {
        let ty = human_type("inspection-exit");
        let world = crate::world_data::WorldData::default();
        let bus = player_bus("inspection-exit");
        let current_position = bus.cabin.graph.points[0].as_dvec3();
        let buses = vec![bus];
        let bus_ix = [(BusId::Player, 0)].into_iter().collect();
        let mut people = PeopleSim::new(std::path::Path::new("/nonexistent"), 200);
        let mut inspector = boarding(&ty, 1, Task::InBusToPlace);
        let pax = match &mut inspector.state {
            State::Pax(pax) => pax,
            _ => unreachable!(),
        };
        pax.inside = Some(BusId::Player);
        pax.pos = current_position;
        pax.seat = Some(0);
        pax.is_inspector = true;
        people.people = vec![inspector];
        people.seats.insert(BusId::Player, vec![true]);
        let mut stop = people.build_pax_stop(&world, None, 77, DVec3::ZERO, 0.0, "Střížkov");
        stop.buses.push((BusId::Player, true));
        people.stops.insert(77, stop);
        people.ticket_inspection.stop = Some((77, "Střížkov".into()));
        people.ticket_inspection.inspector = Some(1);

        people.finish_ticket_inspection(&buses, &bus_ix, &world);

        let inspector = people.pax(0).unwrap();
        assert_eq!(inspector.task, Task::InBusToExit);
        assert_eq!(inspector.pt, Some(0));
        assert_eq!(inspector.pos, current_position);
        assert_eq!(inspector.seat, None);
        assert_eq!(people.seats[&BusId::Player], [false]);
    }

    /// With passengers off (only the player's avatar walks) no inspector is made, and an
    /// inspection that was drawn is dropped.
    #[test]
    fn no_inspector_with_passengers_off() {
        let world = crate::world_data::WorldData::default();
        let buses = vec![player_bus("inspection-off")];
        let bus_ix = [(BusId::Player, 0)].into_iter().collect();
        let mut people = PeopleSim::new(std::path::Path::new("/nonexistent"), 200);
        people.avatar_only = true;
        people.duty = Some((std::sync::Arc::new(trip()), 0, false));
        people.ticket_inspection.stop = Some((3, "Middle".into()));
        let mut remove = Vec::new();
        people.check_ticket_inspection(&buses, &bus_ix, &world, &mut remove);
        assert!(people.people.is_empty());
        assert!(people.ticket_inspection.stop.is_none());
        assert!(people.ticket_inspection.inspector.is_none());
    }
}
