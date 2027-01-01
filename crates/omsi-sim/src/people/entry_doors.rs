//! Which doors of the player's bus passengers may board through (#3124),
//! which entry a passenger walks to (`choose_entry`), and whether a
//! doorway stands open (`door_point_open`).

use super::pax_stops::entry_on_platform;
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EntryDoors {
    #[default]
    AsBus,
    First,
    FirstTwo,
    Last,
}

impl EntryDoors {
    pub fn from_setting(mode: &str) -> EntryDoors {
        let m = mode
            .trim()
            .to_ascii_lowercase()
            .replace([' ', '-', '/'], "_");
        match m.as_str() {
            "first" | "front" | "front_door" | "first_door" => EntryDoors::First,
            "first_two" | "first2" | "front_two" | "front2" | "both" => EntryDoors::FirstTwo,
            "last" | "rear" | "back" | "rear_door" | "last_door" | "back_door" => EntryDoors::Last,
            _ => EntryDoors::AsBus,
        }
    }

    pub fn writing(&self) -> &'static str {
        match self {
            EntryDoors::AsBus => "as_bus",
            EntryDoors::First => "first",
            EntryDoors::FirstTwo => "first_two",
            EntryDoors::Last => "last",
        }
    }

    pub fn allows(&self, k: usize, count: usize) -> bool {
        match self {
            EntryDoors::AsBus => true,
            EntryDoors::First => k == 0,
            EntryDoors::FirstTwo => k < 2,
            EntryDoors::Last => count > 0 && k + 1 == count,
        }
    }
}

impl PeopleSim {
    /// Whether passenger `i` of `bn` boards by the accessible door alone: a wheelchair user,
    /// or a pram for the bay.
    pub(super) fn by_access_door(&self, i: usize, bn: &BusNow) -> bool {
        let bay = || {
            let seat = self.pax(i).and_then(|p| p.seat);
            (seat.and_then(|k| bn.cabin.seats.get(k))).is_some_and(|s| s.wheelchair)
        };
        self.wheelchair(i) || (self.people[i].carry == Carry::Pram && bay())
    }

    /// The door point passenger `i` boards `bn` by where that is not one of its entries by
    /// number: the accessible door, or an exit let in through (`exits_let_in`).
    pub(super) fn boarding_point(&self, i: usize, bn: &BusNow) -> Option<usize> {
        match self.by_access_door(i, bn) {
            true => self.access_door_point_of(i, bn),
            false => self.pax(i)?.access_door_point,
        }
    }

    /// The exits of the player's bus that let people in as well: with rear door boarding, or
    /// the rear door alone chosen, those at a doorway without an `[entry]`. Most buses give
    /// their rear doors as exits only, and the settings did nothing on them (#5480).
    pub(super) fn exits_let_in(&self, bn: &BusNow) -> Vec<usize> {
        let wanted =
            self.conductor || self.rear_door_boarding || self.entry_doors == EntryDoors::Last;
        if !wanted || bn.id != BusId::Player {
            return Vec::new();
        }
        let is_entry = |point| (bn.cabin.entries.iter()).any(|d| in_doorway(bn, point, d));
        (bn.cabin.exits.iter().enumerate())
            .filter(|(_, d)| d.point.is_some_and(|point| !is_entry(point)))
            .map(|(k, _)| k)
            .collect()
    }

    /// sub_625b98: the entry to walk to, every frame on the way (the nearest open one or
    /// one with a button; one selling tickets for a buyer), and its index for the request.
    pub fn choose_entry(&mut self, i: usize, buses: &[BusNow], bus_ix: &HashMap<BusId, usize>) {
        let p = self.pax(i).unwrap().clone();
        let Some(bn) = p.bus.and_then(|b| bus_ix.get(&b).map(|k| &buses[*k])) else {
            return;
        };
        let here = match p.inside {
            Some(_) => p.pos.as_vec3(),
            None => bn.to_local(p.pos),
        };
        // (the doors of the sections of the place reserved)
        let group = p.seat.and_then(|k| bn.cabin.seats.get(k)).map(|s| s.group);
        let side = p
            .stop
            .and_then(|stop| self.preferred_entry_side(stop, bn, p.pos));
        // Never select the opposite doors just because they are closer or open:
        // on central BRT platforms this sent people straight through the bus.
        // (#3124) the doors the player's bus lets the passengers in through, and none
        // other - a line boarding at the front door only leaves the rest of them shut to
        // the people, however near or however open they are. AI and remote buses keep
        // their own door choices.
        let is_player = bn.id == BusId::Player;
        let is_inspector = p.is_inspector;
        // a wheelchair user boards by the accessible door only (the bay
        // path's, or the ramp/lift door); a pram in the bay likewise
        let access_door = self.by_access_door(i, bn);
        // a ramp at each side: the one at the side they board by, and its door
        let ramp_point = (self.wheelchair(i) && bn.cabin.access_signals.picks_door())
            .then(|| {
                self.pick_ramp_door(i, bn);
                self.pax(i).unwrap().access_door_point
            })
            .flatten();
        let access_point = access_door
            .then(|| ramp_point.or_else(|| bn.cabin.accessible_door_point(p.seat)))
            .flatten();
        let access_entry = access_door
            .then(|| match ramp_point {
                Some(point) => bn.cabin.entries.iter().position(|d| d.point == Some(point)),
                None => bn.cabin.accessible_entry(p.seat),
            })
            .flatten();
        // the accessible door declared an exit only: board by that door
        // point all the same - the chosen system's door, not a nearer
        // entry the ramp or lift does not serve
        if access_door && access_entry.is_none() {
            if let Some(point) = access_point {
                let p = self.pax_mut(i).unwrap();
                if let Some(q) = bn.cabin.graph.points.get(point) {
                    p.target = q.as_dvec3();
                    p.target_bus = true;
                }
                p.door = bn.cabin.exits.iter().position(|d| d.point == Some(point));
                p.access_door_point = Some(point);
                if p.access_phase == AccessPhase::WaitingRampBoard {
                    p.access_door = p.door;
                }
                self.aim_at_way(i, bn);
                return;
            }
        }
        // while a wheelchair crossing uses the ramp/lift door, nobody else
        // boards through it: another door, or the queue waits at this one
        let busy_door = if access_door {
            None
        } else {
            // (who is nearer than a wheelchair user waiting outside is in before them)
            let own = p.door.and_then(|k| bn.cabin.entries.get(k)?.point);
            let busy = super::access::kept_clear(&bn.cabin.entries, self.access_entry_busy(bn));
            busy.filter(|d| {
                own != Some(*d)
                    || !self
                        .door_kept(bn)
                        .is_some_and(|(_, who)| self.comes_after(who, i, bn))
            })
        };
        // (rear door boarding is for every door, whatever the other setting says)
        let doors = match (self.conductor && is_player) || self.rear_door_boarding {
            true => EntryDoors::AsBus,
            false => self.entry_doors,
        };
        // the entries, then the exits that let people in: a door's number counts through both
        let let_in = match access_door {
            true => Vec::new(),
            false => self.exits_let_in(bn),
        };
        let own_entries = bn.cabin.entries.len();
        let entry_count = own_entries + let_in.len();
        let door_at = |k: usize| match k.checked_sub(own_entries) {
            None => bn.cabin.entries.get(k),
            Some(j) => let_in.get(j).and_then(|e| bn.cabin.exits.get(*e)),
        };
        let kept = self.door_kept(bn).map(|(point, _)| point);
        let mut points = bn.cabin.entry_points();
        points.extend(let_in.iter().map(|e| bn.cabin.exits[*e].point));
        let group_entries = bn.cabin.in_group(points, group);
        // (a shut wing gives way to the open one beside it, #5113)
        let other_wing = |k: usize| bn.cabin.open_wing_beside(k, &bn.entry_open);
        let allowed = |k: usize| {
            doors.allows(k, entry_count)
                || (0..entry_count)
                    .any(|j| doors.allows(j, entry_count) && other_wing(j) == Some(k))
        };
        let has_allowed = group_entries.iter().enumerate().any(|(k, point)| {
            point.is_some()
                && door_at(k).is_some_and(|door| entry_on_platform(side, door.side))
                && (is_inspector || allowed(k))
        });
        let list: Vec<_> = group_entries
            .into_iter()
            .enumerate()
            .map(|(k, point)| {
                if access_door && access_point.is_some() {
                    return (access_entry == Some(k)).then_some(point).flatten();
                }
                if busy_door.is_some() && busy_door == point {
                    return None;
                }
                if k >= own_entries && kept.is_some() && kept == point {
                    return None;
                }
                if door_at(k).is_some_and(|door| entry_on_platform(side, door.side))
                    && other_wing(k).is_none()
                    && (!is_player || is_inspector || !has_allowed || allowed(k))
                {
                    point
                } else {
                    None
                }
            })
            .collect();
        let mut flags = bn.cabin.entry_flags();
        // (nobody sells tickets at an exit)
        flags.resize(entry_count, (true, false));
        let open: Vec<bool> = (0..list.len())
            .map(|k| match k.checked_sub(own_entries) {
                None => bn.entry_open.get(k),
                Some(j) => bn.exit_open.get(let_in[j]),
            })
            .map(|o| o.copied().unwrap_or(false))
            .collect();
        // on the bay's path the ticket is already dealt with (see `set_task`)
        let is_buying = p.ticket == TICKET_BUY
            && !(self.conductor && is_player)
            && !(access_point.is_some()
                || (self.wheelchair(i) && p.seat.is_some_and(|k| bn.cabin.bay_path(k).is_some())));
        // A buyer skips the `{noticketsale}` doors only as `omsi_nearest` does (sub_625b98
        // asks sub_72506c to avoid them for a passenger in state 3): with every door that sells shut and no
        // button, Omsi.exe searches again without it and the buyer walks to an open door
        // that sells none (#3759: they went to the shut front door while the rear stood
        // open). Only the player's own door set (#3124, not Omsi.exe's) keeps them off
        // those doors for good.
        let restrict_noticketsale = is_buying && is_player && doors != EntryDoors::AsBus;
        let search_list: Vec<_> = if restrict_noticketsale {
            list.iter()
                .enumerate()
                .map(|(k, pt)| {
                    if flags.get(k).is_some_and(|f| f.0) {
                        None
                    } else {
                        *pt
                    }
                })
                .collect()
        } else {
            list.clone()
        };
        // ... unless that leaves the buyer no door at all (`last` on a bus whose rear door
        // sells no tickets): then they go to an allowed door as anybody else would, instead
        // of never boarding.
        let search_list = if restrict_noticketsale && search_list.iter().all(Option::is_none) {
            list.clone()
        } else {
            search_list
        };
        // Rear door boarding (#4055): the doors past the front one count too, open or shut,
        // so the nearest one wins instead of the queue filing to the front. A door that stays
        // shut while another of the bus is open - a bus whose script never opens it - sends
        // the passenger back to the open doors after `OTHER_DOOR_AFTER`, and the others with
        // them (#5190), so the option cannot leave anybody standing at a door that will not
        // open.
        let pt = if self.rear_door_boarding {
            let fallback = p
                .door_since
                .is_some_and(|since| self.time - since > OTHER_DOOR_AFTER);
            let own = p.door;
            let entry = |fallback| {
                bn.cabin
                    .entry_nearest(here, &search_list, is_buying, &flags, &open, fallback)
            };
            let is_shut = |d: &usize| !open.get(*d).copied().unwrap_or(false);
            let door_of =
                |pt: Option<usize>| pt.and_then(|t| list.iter().position(|e| *e == Some(t)));
            let left_shut = self.left_shut.entry(bn.id).or_default();
            left_shut.retain(is_shut);
            let pt = entry(fallback);
            let door = door_of(pt);
            if fallback {
                if let Some(d) = own.filter(|d| door.is_some_and(|k| !is_shut(&k)) && is_shut(d)) {
                    if !left_shut.contains(&d) {
                        left_shut.push(d);
                    }
                }
                pt
            } else if door.is_some_and(|d| left_shut.contains(&d)) {
                entry(true)
            } else {
                pt
            }
        } else if self.conductor && is_player {
            let any_open = search_list
                .iter()
                .enumerate()
                .any(|(k, pt)| pt.is_some() && open.get(k).copied().unwrap_or(false));
            if any_open {
                let open_flags: Vec<_> = flags.iter().map(|f| (f.0, false)).collect();
                bn.cabin.omsi_nearest(
                    here,
                    &search_list,
                    false,
                    false,
                    Some(&open_flags),
                    Some(&open),
                )
            } else {
                bn.cabin
                    .omsi_nearest(here, &search_list, false, false, Some(&flags), None)
            }
        } else {
            bn.cabin
                .omsi_nearest(
                    here,
                    &search_list,
                    is_buying,
                    false,
                    Some(&flags),
                    Some(&open),
                )
                .or_else(|| {
                    bn.cabin
                        .omsi_nearest(here, &search_list, is_buying, false, Some(&flags), None)
                })
        };
        let p = self.pax_mut(i).unwrap();
        if let Some(q) = pt.and_then(|k| bn.cabin.graph.points.get(k)) {
            p.target = q.as_dvec3();
            p.target_bus = true;
        }
        p.door = pt.and_then(|t| list.iter().position(|e| *e == Some(t)));
        if access_point.is_some() {
            p.access_door_point = access_point;
        } else if !access_door {
            p.access_door_point = pt.filter(|_| p.door.is_some_and(|d| d >= own_entries));
        }
        if p.access_phase == AccessPhase::WaitingRampBoard {
            p.access_door = p.door;
        }
        self.aim_at_way(i, bn);
    }
}

/// Whether door `d` is a leaf of the doorway at path point `point` of
/// bus `bn`: the door at that point, or its other leaf - same side,
/// section and group, its threshold within a doorway's width along the
/// bus (the leaves of one doorway stand closer than two doorways do).
pub(crate) fn in_doorway(bn: &BusNow, point: usize, d: &Door) -> bool {
    bn.cabin
        .entries
        .iter()
        .chain(&bn.cabin.exits)
        .find(|o| o.point == Some(point))
        .is_some_and(|o| {
            d.side == o.side
                && d.group == o.group
                && d.part.0 == o.part.0
                && (d.inside.y - o.inside.y).abs() < 1.4
                && (d.inside.x - o.inside.x).abs() < 0.6
        })
}

/// Whether the doorway at path point `point` of bus `bn` stands open,
/// read in whichever list declares its leaves: an entry-only door (the
/// stock MAN's front lift door) by its entry states, an exit-only door
/// by its exit states, either leaf open counting. Another doorway
/// standing open - the other system's - says nothing about this one.
pub fn door_point_open(bn: &BusNow, point: usize) -> bool {
    bn.cabin
        .entries
        .iter()
        .enumerate()
        .any(|(k, d)| in_doorway(bn, point, d) && bn.entry_open.get(k).copied().unwrap_or(false))
        || bn
            .cabin
            .exits
            .iter()
            .enumerate()
            .any(|(k, d)| in_doorway(bn, point, d) && bn.exit_open.get(k).copied().unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_spell_the_door_sets() {
        for as_bus in ["as_bus", "bus", "vehicle", "omsi", "", "whatever"] {
            assert_eq!(
                EntryDoors::from_setting(as_bus),
                EntryDoors::AsBus,
                "{as_bus:?}"
            );
        }
        for front in ["first", "front", "FRONT", "front door", "front_door"] {
            assert_eq!(
                EntryDoors::from_setting(front),
                EntryDoors::First,
                "{front:?}"
            );
        }
        for two in ["first_two", "first2", "front_two", "both"] {
            assert_eq!(
                EntryDoors::from_setting(two),
                EntryDoors::FirstTwo,
                "{two:?}"
            );
        }
        for rear in ["last", "rear", "back", "rear door"] {
            assert_eq!(EntryDoors::from_setting(rear), EntryDoors::Last, "{rear:?}");
        }
        assert_eq!(EntryDoors::default(), EntryDoors::AsBus);
        for d in [
            EntryDoors::AsBus,
            EntryDoors::First,
            EntryDoors::FirstTwo,
            EntryDoors::Last,
        ] {
            assert_eq!(EntryDoors::from_setting(d.writing()), d);
        }
    }

    #[test]
    fn which_entries_a_door_set_lets_through() {
        let three = |d: EntryDoors| (0..3).filter(|k| d.allows(*k, 3)).collect::<Vec<_>>();
        assert_eq!(three(EntryDoors::AsBus), vec![0, 1, 2]);
        assert_eq!(three(EntryDoors::First), vec![0]);
        assert_eq!(three(EntryDoors::FirstTwo), vec![0, 1]);
        assert_eq!(three(EntryDoors::Last), vec![2]);
        for d in [EntryDoors::First, EntryDoors::FirstTwo, EntryDoors::Last] {
            assert_eq!(
                (0..1).filter(|k| d.allows(*k, 1)).collect::<Vec<_>>(),
                vec![0],
                "{d:?}"
            );
        }
        assert_eq!(
            (0..2)
                .filter(|k| EntryDoors::Last.allows(*k, 2))
                .collect::<Vec<_>>(),
            vec![1]
        );
        for d in [EntryDoors::First, EntryDoors::FirstTwo, EntryDoors::Last] {
            assert!((0..0).filter(|k| d.allows(*k, 0)).count() == 0, "{d:?}");
        }
    }
}
