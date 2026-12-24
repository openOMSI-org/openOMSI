//! What the people drawn for each other are, over the network: the figure, and what tells
//! two people of one figure apart - what they carry and their clothes. The game that has a
//! person says it (`DESC`); drawn from the id on each side, a wheelchair user of one player
//! was somebody on foot for the others, and a stranger got the wheelchair.

use super::{CAR_RADIUS, DVec2, DVec3, HashMap, HashSet, PERSON_RADIUS, RELAYED, Upstream};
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

/// Descriptions a client sends the host a second, and at once after a quiet while: the host
/// takes 10 a second of these and the claims together (`MESSAGE_RATE`) and drops the rest.
const TOLD_PER_SECOND: f32 = 5.0;
const TOLD_AT_ONCE: f32 = 8.0;

/// What a client has told the host of its own people. Nobody asks for a description lost on
/// the way up, so each is told again after a while: sent once, all at once, a full bus's
/// riders past the twentieth were never seen by anybody else.
#[derive(Default)]
pub(super) struct Telling {
    told: HashMap<u32, (Look, u8, f32)>,
    room: f32,
}

impl Telling {
    pub fn tick(&mut self, dt: f32) {
        self.room = (self.room + dt * TOLD_PER_SECOND).min(TOLD_AT_ONCE);
        for t in self.told.values_mut() {
            t.2 += dt;
        }
    }

    /// Whether person `id` is to be told (again).
    pub fn due(&self, id: u32, look: Look) -> bool {
        self.told.get(&id).is_none_or(|(l, times, age)| {
            let after = match times {
                0 | 1 => 2.0,
                2 => 10.0,
                _ => 60.0,
            };
            *l != look || *age >= after
        })
    }

    /// Those of `due` that go now, the ones never told first; the others wait their turn.
    pub fn take(&mut self, mut due: Vec<Desc>) -> Vec<Desc> {
        due.sort_by_key(|Desc::Person { id, look, .. }| {
            let known = self.told.get(id).filter(|t| Some(t.0) == *look);
            known.map_or(0, |t| t.1)
        });
        due.truncate(self.room.max(0.0) as usize);
        self.room -= due.len() as f32;
        for Desc::Person { id, look, .. } in &due {
            let look = look.unwrap_or_default();
            let t = self.told.entry(*id).or_insert((look, 0, 0.0));
            *t = (
                look,
                if t.0 == look {
                    t.1.saturating_add(1)
                } else {
                    1
                },
                0.0,
            );
        }
        due
    }

    /// Somebody gone is told anew if they come back.
    pub fn keep(&mut self, seen: &HashSet<u32>) {
        self.told.retain(|id, _| seen.contains(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desc(id: u32, carries: u8) -> Desc {
        Desc::Person {
            id,
            file: "Humans/a.hum".into(),
            look: Some(Look {
                carries,
                clothes: 0,
            }),
        }
    }

    /// Fifty riders at once: every one is told before anybody is told twice, never more a
    /// second than the host takes.
    #[test]
    fn a_full_bus_is_told_at_a_pace_the_host_takes() {
        let look = Look::default();
        let mut t = Telling::default();
        let mut first = HashSet::new();
        let (mut sent, mut at_all) = (0, None);
        for step in 0..160 {
            t.tick(0.125);
            let due = (0..50).filter(|id| t.due(*id, look));
            let now = t.take(due.map(|id| desc(id, 0)).collect());
            sent += now.len();
            first.extend(now.iter().map(|Desc::Person { id, .. }| *id));
            if first.len() == 50 && at_all.is_none() {
                at_all = Some((step, sent));
            }
            assert!(sent as f32 <= TOLD_AT_ONCE + (step + 1) as f32 * 0.125 * 5.0);
        }
        let (step, sent) = at_all.expect("all are told");
        assert_eq!(sent, 50, "nobody twice before the last was told");
        assert!(step <= 81, "{step}");
    }

    #[test]
    fn a_changed_look_is_told_at_once_and_an_unchanged_one_again_later() {
        let mut t = Telling::default();
        t.tick(10.0);
        assert_eq!(t.take(vec![desc(1, 0)]).len(), 1);
        assert!(!t.due(1, Look::default()));
        let chair = Look {
            carries: 10,
            clothes: 0,
        };
        assert!(t.due(1, chair));
        t.tick(2.0);
        assert!(t.due(1, Look::default()), "the one before may be lost");
        t.keep(&HashSet::new());
        assert!(t.due(1, Look::default()));
    }

    /// The code of everything somebody can carry comes back as it was.
    #[test]
    fn looks_cross_the_wire() {
        for code in 0..=10 {
            let look = Look {
                carries: code,
                clothes: 3,
            };
            assert_eq!(wire(local(look)), look);
        }
        assert_eq!(
            local(Look {
                carries: 200,
                clothes: 0
            })
            .carry,
            Carry::None
        );
    }

    #[test]
    fn a_relayed_person_asked_for_is_described() {
        let mut up = Upstream::default();
        let local = (1 << 29) + 7;
        up.ids.insert(3, local);
        let look = Some(Look {
            carries: 10,
            clothes: 2,
        });
        up.files.insert(3, ("Humans/a.hum".into(), look));
        let ups = HashMap::from_iter([(1, up)]);
        let ask = |id| describe(None, &ups, EntityRef { person: true, id });
        assert_eq!(
            ask(relayed_id(local)),
            Some(Desc::Person {
                id: relayed_id(local),
                file: "Humans/a.hum".into(),
                look
            })
        );
        assert_eq!(ask(RELAYED | 99), None);
        assert_eq!(ask(7), None);
    }
}
