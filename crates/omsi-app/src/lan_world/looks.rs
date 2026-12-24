//! What the people drawn for each other are, over the network: the figure, and what tells
//! two people of one figure apart - what they carry and their clothes. The game that has a
//! person says it (`DESC`); drawn from the id on each side, a wheelchair user of one player
//! was somebody on foot for the others, and a stranger got the wheelchair.

use super::{CAR_RADIUS, DVec2, DVec3, HashMap, PERSON_RADIUS, RELAYED, Upstream};
use crate::humans::Humans;
use omsi_net::world::{Desc, EntityRef, Look, PersonPlace, PersonState};
use omsi_sim::people::belongings::Carry;
use omsi_sim::people::{LanPerson, Looks};

/// A client's person as described to us: their file and their looks (None: a game that does
/// not say them).
pub(super) type Described = (String, Option<Look>);

pub(super) fn wire(l: Looks) -> Look {
    Look {
        carries: l.carry.code(),
        clothes: l.clothes.min(u8::MAX as usize) as u8,
    }
}

pub(super) fn local(l: Look) -> Looks {
    Looks {
        carry: Carry::from_code(l.carries),
        clothes: l.clothes as usize,
    }
}

/// One of our people, for the others.
pub(super) fn person_desc(id: u32, p: &LanPerson) -> Desc {
    Desc::Person {
        id,
        file: Humans::type_file(&p.ty),
        look: Some(wire(p.looks)),
    }
}

/// The id a client's person (`local` here) has at the other clients.
pub(super) fn relayed_id(local: u32) -> u32 {
    RELAYED | (local.wrapping_sub(1 << 29) & 0x3F_FFFF)
}

/// What a person a client asks for is (host): one of ours, or another client's passed on -
/// theirs were never answered, and stayed out of sight when their one description was lost.
/// (The cars are told with their rows: `traffic_table`.)
pub(super) fn describe(
    humans: Option<&Humans>,
    ups: &HashMap<u32, Upstream>,
    r: EntityRef,
) -> Option<Desc> {
    if !r.person {
        return None;
    }
    if r.id & RELAYED == RELAYED {
        let (file, look) = ups.values().find_map(|up| {
            let (pid, _) = up.ids.iter().find(|(_, l)| relayed_id(**l) == r.id)?;
            up.files.get(pid)
        })?;
        return Some(Desc::Person {
            id: r.id,
            file: file.clone(),
            look: *look,
        });
    }
    let (ty, looks) = humans?.lan_people_by_id(r.id)?;
    Some(Desc::Person {
        id: r.id,
        file: Humans::type_file(&ty),
        look: Some(wire(looks)),
    })
}

/// Gather other players' people and riders near the receiving player.
pub(super) fn gather_relayed_people(
    ups: &HashMap<u32, Upstream>,
    vehicle_positions: &[(u32, DVec3)],
    id: u32,
    at: DVec3,
    others: &mut Vec<(PersonState, Desc)>,
) {
    for (peer, up) in ups {
        if *peer == id {
            continue;
        }
        let bus_near = vehicle_positions
            .iter()
            .any(|(pp, pos)| pp == peer && (*pos - at).truncate().length() < CAR_RADIUS);
        for (pid, track) in &up.tracks {
            let (Some(local), Some(last), Some((file, look))) =
                (up.ids.get(pid), track.samples.last(), up.files.get(pid))
            else {
                continue;
            };
            let near = match last.v.place {
                PersonPlace::Foot { x, y, .. } => {
                    (DVec2::new(x, y) - at.truncate()).length() < PERSON_RADIUS
                }
                PersonPlace::Aboard { .. } => bus_near,
            };
            if !near {
                continue;
            }
            let mut st = last.v;
            st.id = relayed_id(*local);
            if let PersonPlace::Foot {
                ref mut waiting, ..
            } = st.place
            {
                *waiting = None;
            }
            let desc = Desc::Person {
                id: st.id,
                file: file.clone(),
                look: *look,
            };
            others.push((st, desc));
        }
    }
}

#[cfg(test)]
#[path = "looks_tests.rs"]
mod tests;
