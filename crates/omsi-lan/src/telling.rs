//! What tells people of one figure apart, over the network, and when a client tells the host
//! of its own people (`DESC`): at a pace the host takes.

use omsi_net::world::{Desc, Look};
use omsi_sim::people::Looks;
use omsi_sim::people::belongings::Carry;
use std::collections::HashMap;

/// What a person looks like, as it is sent.
pub fn wire(l: Looks) -> Look {
    Look {
        carries: l.carry.code(),
        clothes: l.clothes.min(u8::MAX as usize) as u8,
    }
}

/// And as it is drawn.
pub fn local(l: Look) -> Looks {
    Looks {
        carry: Carry::from_code(l.carries),
        clothes: l.clothes as usize,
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
pub struct Telling {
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
    pub fn keep(&mut self, here: impl Fn(u32) -> bool) {
        self.told.retain(|id, _| here(*id));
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
        let mut first = std::collections::HashSet::new();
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
        t.keep(|_| false);
        assert!(t.due(1, Look::default()));
    }
}
